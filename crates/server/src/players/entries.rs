use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};
use calcite_java::date::{JavaDate, ListDateFormat};
use calcite_java::gson::Json;
use calcite_java::uuid::{uuid_from_string, uuid_to_string};

use super::stored::{Entry, as_string, text};
use crate::messages::Profile;

const UNKNOWN_SOURCE: &str = "(Unknown)";
const NEVER_EXPIRES: &str = "forever";
const MAX_PERMISSION_LEVEL: i64 = 4;

type Object = Map<String, Value>;

static BAN_LIST_DATES: LazyLock<Mutex<ListDateFormat>> = LazyLock::new(|| Mutex::new(ListDateFormat::default()));

pub fn ban_list_dates() -> MutexGuard<'static, ListDateFormat> {
    BAN_LIST_DATES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct BanDetails {
    created: JavaDate,
    pub source: String,
    pub expires: Option<JavaDate>,
    pub reason: Option<String>,
}

pub struct UserBan {
    pub user: Profile,
    pub details: BanDetails,
}

pub struct IpBan {
    pub details: BanDetails,
}

pub struct Op {
    user: Profile,
    level: i64,
    pub bypasses_player_limit: bool,
}

impl Op {
    pub fn new(user: Profile, level: u8, bypasses_player_limit: bool) -> Op {
        Op {
            user,
            level: i64::from(level),
            bypasses_player_limit,
        }
    }

    pub fn level(&self) -> u8 {
        self.level.clamp(0, 4) as u8
    }

    pub fn name(&self) -> &str {
        &self.user.name
    }

    pub fn user(&self) -> &Profile {
        &self.user
    }
}

pub fn name_and_id(object: &Object) -> Result<Option<Profile>, String> {
    if !object.contains_key("uuid") || !object.contains_key("name") {
        return Ok(None);
    }
    let uuid = text(object, "uuid")?.unwrap_or_default();
    let Some(id) = uuid_from_string(&uuid) else {
        return Ok(None);
    };
    let name = text(object, "name")?.unwrap_or_default();
    Ok(Some(Profile {
        id,
        name,
        properties: Vec::new(),
    }))
}

fn user_fields(user: &Profile) -> Vec<(String, Json)> {
    vec![
        ("uuid".to_owned(), Json::Text(uuid_to_string(user.id))),
        ("name".to_owned(), Json::Text(user.name.clone())),
    ]
}

impl BanDetails {
    pub fn new(source: String, reason: Option<String>) -> BanDetails {
        BanDetails {
            created: JavaDate::now(),
            source,
            expires: None,
            reason,
        }
    }

    pub fn converted(created: Option<JavaDate>, source: Option<String>, expires: Option<JavaDate>, reason: Option<String>) -> BanDetails {
        BanDetails {
            created: created.unwrap_or_else(JavaDate::now),
            source: source.unwrap_or_else(|| UNKNOWN_SOURCE.to_owned()),
            expires,
            reason,
        }
    }

    fn parse(object: &Object, now: JavaDate) -> Result<BanDetails, String> {
        let created = text(object, "created")?.map_or(Some(now), |date| ban_list_dates().parse(&date));
        Ok(BanDetails {
            created: created.unwrap_or(now),
            source: text(object, "source")?.unwrap_or_else(|| UNKNOWN_SOURCE.to_owned()),
            expires: text(object, "expires")?.and_then(|date| ban_list_dates().parse(&date)),
            reason: text(object, "reason")?,
        })
    }

    pub fn created(&self) -> JavaDate {
        self.created
    }

    pub fn same_ban(&self, other: &BanDetails) -> bool {
        self.source == other.source && self.expires == other.expires && self.reason == other.reason
    }

    pub fn expired(&self, now: JavaDate) -> bool {
        self.expires.is_some_and(|expires| expires < now)
    }

    fn fields(&self) -> Vec<(String, Json)> {
        let dates = ban_list_dates();
        let expires = self.expires.map_or(NEVER_EXPIRES.to_owned(), |date| dates.format(date));
        vec![
            ("created".to_owned(), Json::Text(dates.format(self.created))),
            ("source".to_owned(), Json::Text(self.source.clone())),
            ("expires".to_owned(), Json::Text(expires)),
            (
                "reason".to_owned(),
                self.reason.clone().map_or(Json::Null, Json::Text),
            ),
        ]
    }
}

impl UserBan {
    pub fn parse(object: &Object, now: JavaDate) -> Result<Option<(String, UserBan)>, String> {
        let user = name_and_id(object)?;
        let details = BanDetails::parse(object, now)?;
        Ok(user.map(|user| (uuid_to_string(user.id), UserBan { user, details })))
    }
}

impl Entry for UserBan {
    fn to_json(&self, _: &str) -> Json {
        let mut fields = user_fields(&self.user);
        fields.extend(self.details.fields());
        Json::Object(fields)
    }
}

impl IpBan {
    pub fn parse(object: &Object, now: JavaDate) -> Result<Option<(String, IpBan)>, String> {
        let ip = text(object, "ip")?;
        let details = BanDetails::parse(object, now)?;
        Ok(ip.map(|ip| {
            let ip=super::normalized_ip(&ip).unwrap_or(ip);
            (ip, IpBan { details })
        }))
    }
}

impl Entry for IpBan {
    fn to_json(&self, ip: &str) -> Json {
        let mut fields = vec![("ip".to_owned(), Json::Text(ip.to_owned()))];
        fields.extend(self.details.fields());
        Json::Object(fields)
    }
}

impl Op {
    pub fn parse(object: &Object) -> Result<Option<(String, Op)>, String> {
        let user = name_and_id(object)?;
        let level = match object.get("level") {
            Some(value) => java_int(value)?.clamp(0, MAX_PERMISSION_LEVEL),
            None => 0,
        };
        let bypasses_player_limit = match object.get("bypassesPlayerLimit") {
            Some(Value::Bool(flag)) => *flag,
            Some(value) => as_string(value)?.eq_ignore_ascii_case("true"),
            None => false,
        };
        Ok(user.map(|user| {
            let op = Op {
                user,
                level,
                bypasses_player_limit,
            };
            (uuid_to_string(op.user.id), op)
        }))
    }
}

impl Entry for Op {
    fn to_json(&self, _: &str) -> Json {
        let mut fields = user_fields(&self.user);
        fields.push(("level".to_owned(), Json::Int(self.level)));
        fields.push((
            "bypassesPlayerLimit".to_owned(),
            Json::Bool(self.bypasses_player_limit),
        ));
        Json::Object(fields)
    }
}

fn java_int(value: &Value) -> Result<i64, String> {
    if let Value::Number(number) = value {
        if let Some(whole) = number.as_i64() {
            return Ok(i64::from(whole as i32));
        }
        return Ok(number.as_f64().map_or(0, |real| i64::from(real as i32)));
    }
    let text = as_string(value)?;
    text.parse::<i32>()
        .map(i64::from)
        .map_err(|_| format!("java.lang.NumberFormatException: For input string: \"{text}\""))
}

impl Entry for Profile {
    fn to_json(&self, _: &str) -> Json {
        Json::Object(user_fields(self))
    }
}
