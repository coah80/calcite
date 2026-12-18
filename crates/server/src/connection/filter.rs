use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::oneshot;
use calcite_plugins::PacketChannel;
use calcite_protocol::split_frame;
use super::{Connection,Flow,Phase};
use crate::messages::Event;

pub struct PacketRequest{
    pub channel:Arc<PacketChannel>,
    pub inbound:bool,
    pub packets:Vec<Vec<u8>>,
    pub reply:oneshot::Sender<Option<Vec<Vec<u8>>>>,
}

impl Connection<'_>{
    pub(super) fn reads_filtered(&self)->bool{
        self.link.channel.intercepts(true)||matches!(self.phase,Phase::Handshake)
            &&self.state.live.channel_listeners.load(Ordering::Acquire)
    }

    pub(super) async fn filter(&mut self,packets:Vec<Vec<u8>>,inbound:bool)->Option<Vec<Vec<u8>>>{
        let (reply,wait)=oneshot::channel();
        let channel=self.link.channel.clone();
        self.state.events.send(Event::Channel(Box::new(PacketRequest{channel,inbound,packets,reply}))).ok()?;
        tokio::time::timeout(crate::clock::real(self.state.read_timeout),wait).await.ok()?.ok()?
    }

    pub(super) async fn flush_packets(&mut self)->Flow{
        if self.pending_packets.is_empty(){return Flow::Continue;}
        let packets=std::mem::take(&mut self.pending_packets);
        self.filtering_bytes=packets.iter().map(Vec::len).sum();
        self.sync_backlog();
        let filtered=self.filter(packets,false).await;
        self.filtering_bytes=0;
        let Some(packets)=filtered else{
            self.sync_backlog();
            return Flow::Close;
        };
        for packet in packets{
            if let Err(error)=self.send_filtered(&packet){
                self.sync_backlog();
                return self.fail(&error);
            }
        }
        self.sync_backlog();
        Flow::Continue
    }

    pub(super) fn queue_status(&mut self,framed:&[u8])->Flow{
        if self.link.channel.intercepts(false){
            let Ok(Some((header,len)))=split_frame(framed)else{return Flow::Close;};
            self.pending_packets.push(framed[header..header+len].to_vec());
        }else{
            self.out.extend_from_slice(framed);
        }
        Flow::Continue
    }

    pub(super) async fn flush_status(&mut self,deadline:tokio::time::Instant)->Flow{
        if let Some(wait)=self.status.take(){
            let Ok(Ok(Some(reply)))=tokio::time::timeout_at(deadline,wait).await else{return Flow::Close;};
            if self.queue_status(&reply)==Flow::Close{return Flow::Close;}
        }
        self.flush_packets().await
    }
}
