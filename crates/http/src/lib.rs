pub mod artifacts;
use std::sync::Arc;
use std::time::Duration;

use ureq::Agent;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

const BUFFER_BYTES: usize = 16 * 1024;

pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls_rustcrypto::provider())
}

pub fn agent(connect_timeout: Duration, read_timeout: Duration) -> Agent {
    configured(connect_timeout, read_timeout, None)
}

pub fn direct(timeout: Duration) -> Agent {
    configured(timeout, timeout, Some(timeout))
}

fn configured(connect_timeout: Duration, read_timeout: Duration, limit: Option<Duration>) -> Agent {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider())
        .build();
    let builder = Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_connect(Some(connect_timeout))
        .timeout_recv_response(Some(read_timeout))
        .timeout_recv_body(Some(read_timeout))
        .tls_config(tls)
        .input_buffer_size(BUFFER_BYTES)
        .output_buffer_size(BUFFER_BYTES);
    let config = match limit {
        Some(timeout) => builder.timeout_global(Some(timeout)).max_redirects(0),
        None => builder,
    }.build();
    Agent::with_parts(config, DefaultConnector::new(), JavaAddressChoice::default())
}

#[derive(Debug, Default)]
struct JavaAddressChoice {
    resolver: DefaultResolver,
}

impl Resolver for JavaAddressChoice {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let resolved = self.resolver.resolve(uri, config, timeout)?;
        let mut chosen = self.empty();
        if let Some(&address) = resolved.iter().find(|address| address.is_ipv4()).or_else(|| resolved.first()) {
            chosen.push(address);
        }
        Ok(chosen)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod test_certificate;
