use std::fmt::Write;
use std::sync::{Arc, RwLock};
use std::sync::atomic::{AtomicBool,Ordering};
use tokio::sync::{oneshot,Semaphore,OwnedSemaphorePermit};
pub use calcite_plugins::SampleEntry;
use calcite_plugins::{PingQuery,PingReply};

use calcite_data::{PROTOCOL_VERSION, VERSION_NAME};
use calcite_java::gson::push_string;
use calcite_java::uuid::uuid_to_string;
use calcite_protocol::{frame, legacy, status};

use crate::properties::ServerProperties;

pub struct StatusRequest{
    pub query:PingQuery,
    pub reply:oneshot::Sender<Option<Vec<u8>>>,
    _permit:OwnedSemaphorePermit,
}

pub struct StatusBoard{
    current:RwLock<Arc<StatusReplies>>,
    listeners:AtomicBool,
    pending:Arc<Semaphore>,
}

impl StatusBoard {
    pub fn new(replies: StatusReplies) -> StatusBoard {
        StatusBoard{current:RwLock::new(Arc::new(replies)),listeners:AtomicBool::new(false),pending:Arc::new(Semaphore::new(64))}
    }

    pub fn watch(&self,active:bool){
        self.listeners.store(active,Ordering::Relaxed);
    }

    pub fn watched(&self)->bool{
        self.listeners.load(Ordering::Relaxed)
    }

    pub fn request(&self,query:PingQuery,reply:oneshot::Sender<Option<Vec<u8>>>)->Option<StatusRequest>{
        let permit=Arc::clone(&self.pending).try_acquire_owned().ok()?;
        Some(StatusRequest{query,reply,_permit:permit})
    }

    pub fn current(&self) -> Arc<StatusReplies> {
        Arc::clone(&self.current.read().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    pub fn replace(&self, replies: StatusReplies) {
        *self.current.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(replies);
    }
}

pub struct StatusReplies {
    pub status: Option<Vec<u8>>,
    pub legacy_before_1_3: Vec<u8>,
    pub legacy_since_1_4: Vec<u8>,
    pub players: Vec<String>,
}

pub struct StatusSnapshot<'a> {
    pub favicon: Option<&'a str>,
    pub online: i32,
    pub sample: &'a [SampleEntry],
    pub enforces_secure_chat: bool,
}

impl StatusReplies {
    pub fn build(properties: &ServerProperties, snapshot: &StatusSnapshot, players: Vec<String>) -> StatusReplies {
        StatusReplies::with_status(properties, status_reply(properties, snapshot,None), players)
    }

    pub fn with_status(properties: &ServerProperties, status: Option<Vec<u8>>, players: Vec<String>) -> StatusReplies {
        let max = properties.max_players;
        let online = players.len() as i32;
        StatusReplies {
            players,
            status,
            legacy_before_1_3: legacy::response(&legacy::before_1_3_text(&properties.motd, online, max)),
            legacy_since_1_4: legacy::response(&legacy::since_1_4_text(VERSION_NAME, &properties.motd, online, max)),
        }
    }
}

pub fn status_reply(properties: &ServerProperties, snapshot: &StatusSnapshot,custom:Option<&PingReply>) -> Option<Vec<u8>> {
    let mut json = String::from("{\"description\":");
    let (max,online,sample,version,protocol,favicon,contact)=if let Some(reply)=custom{
        json.push_str(&reply.motd.json());
        (reply.max,reply.online,reply.sample.as_slice(),reply.version.as_str(),reply.protocol,reply.favicon.as_deref(),reply.contact.as_str())
    }else{
        push_string(&mut json,&properties.motd,false);
        (properties.max_players,snapshot.online,snapshot.sample,VERSION_NAME,PROTOCOL_VERSION,snapshot.favicon,properties.status_contact_details.as_str())
    };
    if !custom.is_some_and(|reply|reply.hide_players){
        write!(json,",\"players\":{{\"max\":{max},\"online\":{online}").expect("String writes never fail");
        push_sample(&mut json, sample);
        json.push('}');
    }
    json.push_str(",\"version\":{\"name\":");
    push_string(&mut json, version, false);
    write!(json, ",\"protocol\":{protocol}}}").expect("String writes never fail");
    if let Some(favicon) = favicon {
        json.push_str(",\"favicon\":");
        push_string(&mut json, favicon, false);
    }
    if snapshot.enforces_secure_chat {
        json.push_str(",\"enforcesSecureChat\":true");
    }
    if !contact.is_empty() {
        json.push_str(",\"contact\":");
        push_string(&mut json, contact, false);
    }
    json.push('}');
    status::status_response(&json).and_then(|body| frame(&body)).ok()
}

fn push_sample(json: &mut String, sample: &[SampleEntry]) {
    if sample.is_empty() {
        return;
    }
    json.push_str(",\"sample\":[");
    for (index, entry) in sample.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push_str("{\"id\":");
        push_string(json, &uuid_to_string(entry.id), false);
        json.push_str(",\"name\":");
        push_string(json, &entry.name, false);
        json.push('}');
    }
    json.push(']');
}
