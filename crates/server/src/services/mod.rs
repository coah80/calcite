mod discovery;
mod fetch;
pub(crate) mod http;
mod ordered_json;
mod keys;
mod profiles;
mod session;

use std::env;
use std::sync::Arc;
use std::time::Duration;

use discovery::{Discovery, Service};
use sha1::{Digest, Sha1};
use fetch::{Fetched, THREAD, Task};
use http::{Failure, Http, current_thread};
use keys::{KeySet, KeySetProblem};

use crate::config::Services as ServicesConfig;
use crate::log;
use crate::properties::ServerProperties;

pub use http::{agent, current_thread as thread_name, standing_in_for};
pub use profiles::Lookup;
pub use session::JoinFailure;

const ENVIRONMENT_VARIABLE: &str = "MINECRAFT_API_ENV";
const DISCOVERY_VARIABLE: &str = "MINECRAFT_API_DISCOVERY_HOST";
const PROPERTIES_ENVIRONMENT: &str = "properties";
const PUBLIC_KEYS: &str = "getPublicKeys";
use crate::log::MAIN_THREAD;
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3600;

pub struct Services {
    http: Http,
    discovery: Arc<Fetched<Discovery>>,
    keys: Arc<Fetched<KeySet>>,
}

impl Services {
    pub fn start(config: &ServicesConfig) -> std::io::Result<Services> {
        let (discovery_url, name) = environment(config);
        log::info_from(
            MAIN_THREAD,
            &format!("Environment: Environment[discoveryUrl={discovery_url}, name={name}]"),
        );
        let http = Http::new(
            Duration::from_millis(config.connect_timeout_millis),
            Duration::from_millis(config.read_timeout_millis),
        );
        let discovery = Arc::new(Fetched::new());
        let keys = Arc::new(Fetched::new());
        let refresh = Duration::from_secs(config.refresh_hours * SECONDS_PER_HOUR);
        let fetch_discovery = {
            let http = http.clone();
            move || match http.get(&discovery_url) {
                Ok(Some(body)) => Discovery::parse(&body)
                    .map(Some)
                    .map_err(|message| Failure::Json(message).exception()),
                Ok(None) => Ok(None),
                Err(failure) => Err(failure.exception()),
            }
        };
        let fetch_keys = || {
            let http = http.clone();
            let discovery = Arc::clone(&discovery);
            move || {
                let url = endpoint(&discovery, Service::Authentication, PUBLIC_KEYS)
                    .map_err(|failure| failure.exception())?;
                Ok(key_set(&http, &url))
            }
        };
        let keys_retry = Duration::from_secs(config.keys_retry_minutes * SECONDS_PER_MINUTE);
        fetch::spawn(
            vec![
                Task::new(
                    Arc::clone(&discovery),
                    Duration::from_secs(config.discovery_retry_minutes * SECONDS_PER_MINUTE),
                    refresh,
                    fetch_discovery,
                ),
                Task::new(Arc::new(Fetched::new()), keys_retry, refresh, fetch_keys()),
                Task::new(Arc::clone(&keys), keys_retry, refresh, fetch_keys()),
            ],
            config.max_backoff_exponent,
        )?;
        Ok(Services {
            http,
            discovery,
            keys,
        })
    }

    pub fn offline(config: &ServicesConfig) -> Services {
        Services {
            http: Http::new(Duration::from_millis(config.connect_timeout_millis), Duration::from_millis(config.read_timeout_millis)),
            discovery: Arc::new(Fetched::unavailable()),
            keys: Arc::new(Fetched::unavailable()),
        }
    }

    pub fn enforces_secure_profile(&self, properties: &ServerProperties) -> bool {
        properties.enforce_secure_profile
            && properties.online_mode
            && self.can_validate_profile_keys()
    }

    pub fn validate_profile_key(&self, payload: &[u8], signature: &[u8]) -> Option<bool> {
        let keys = self.keys.get().filter(|keys| !keys.profile_keys.is_empty())?;
        Some(Self::valid_signature(&keys.profile_keys, payload, signature))
    }

    pub fn validate_property(&self, payload: &[u8], signature: &[u8]) -> bool {
        self.keys.get().is_some_and(|keys| Self::valid_signature(&keys.property_keys, payload, signature))
    }

    fn valid_signature(keys: &[rsa::PublicKey], payload: &[u8], signature: &[u8]) -> bool {
        let digest = Sha1::digest(payload);
        keys.iter().any(|key| key.pkcs1v15_verify_prehash::<Sha1>(&digest, signature).is_ok())
    }

    pub fn can_validate_profile_keys(&self) -> bool {
        self.keys
            .get()
            .is_some_and(|keys| !keys.profile_keys.is_empty())
    }

    fn url(&self, service: Service, key: &str) -> Result<String, Failure> {
        endpoint(&self.discovery, service, key)
    }
}

fn environment(config: &ServicesConfig) -> (String, String) {
    let named = env::var(ENVIRONMENT_VARIABLE).ok().and_then(|name| {
        match name.to_lowercase().as_str() {
            "prod" => Some((config.prod_discovery_url.clone(), "PROD".to_owned())),
            "staging" => Some((config.staging_discovery_url.clone(), "STAGING".to_owned())),
            _ => None,
        }
    });
    named
        .or_else(|| {
            env::var(DISCOVERY_VARIABLE)
                .ok()
                .map(|url| (url, PROPERTIES_ENVIRONMENT.to_owned()))
        })
        .unwrap_or_else(|| (config.prod_discovery_url.clone(), "PROD".to_owned()))
}

fn endpoint(discovery: &Fetched<Discovery>, service: Service, key: &str) -> Result<String, Failure> {
    let unavailable = || Failure::Unavailable("Services are unavailable".to_owned());
    let service_name = service.java_name();
    let Some(discovery) = discovery.get().filter(|discovery| !discovery.offline) else {
        log::warn_from(
            &current_thread(),
            &format!("Services are unavailable, unable to fetch uri for {service_name}/{key}"),
        );
        return Err(unavailable());
    };
    match discovery.endpoint(service, key) {
        Some(uri) => Ok(uri.to_owned()),
        None => {
            log::warn_from(
                &current_thread(),
                &format!("Services are available, but unable to find uri for {service_name}/{key}"),
            );
            Err(unavailable())
        }
    }
}

fn key_set(http: &Http, url: &str) -> Option<KeySet> {
    let request_failed = |exception: String| {
        log::error_from(
            THREAD,
            &format!("Failed to request Minecraft Services public key\n{exception}"),
        );
    };
    let body = match http.get(url) {
        Ok(body) => body?,
        Err(failure) => {
            request_failed(failure.exception());
            return None;
        }
    };
    match KeySet::parse(&body) {
        Ok(keys) => Some(keys),
        Err(KeySetProblem::Response(message)) => {
            request_failed(Failure::Json(message).exception());
            None
        }
        Err(KeySetProblem::Malformed(exception)) => {
            log::error_from(
                THREAD,
                &format!("Received malformed Minecraft Services public key data\n{exception}"),
            );
            None
        }
    }
}
