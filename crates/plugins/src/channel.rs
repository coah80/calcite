use std::net::SocketAddr;
use std::sync::atomic::{AtomicU8, Ordering};

pub struct PacketChannel {
    pub(crate) token: u128,
    pub(crate) local: SocketAddr,
    pub(crate) remote: SocketAddr,
    flags: AtomicU8,
    send:Box<dyn Fn(bool,Vec<u8>)->bool+Send+Sync>,
}

const INBOUND: u8 = 1;
const OUTBOUND: u8 = 2;
const INITIALIZED: u8 = 4;
const CLOSED: u8 = 8;
const PLAY: u8 = 16;

impl PacketChannel {
    pub fn new(token:u64,local:SocketAddr,remote:SocketAddr,send:impl Fn(bool,Vec<u8>)->bool+Send+Sync+'static)->Self{
        Self{token:u128::from(token),local,remote,flags:AtomicU8::new(0),send:Box::new(send)}
    }

    pub(crate) fn emit(&self,inbound:bool,frame:Vec<u8>)->bool{
        !self.closed()&&(self.send)(inbound,frame)
    }

    pub fn initialized(&self)->bool{
        self.flags.load(Ordering::Acquire)&INITIALIZED!=0
    }

    pub fn intercepts(&self,inbound:bool)->bool{
        let mask=if inbound{INBOUND}else{OUTBOUND};
        self.flags.load(Ordering::Acquire)&mask!=0
    }

    pub fn closed(&self)->bool{
        self.flags.load(Ordering::Acquire)&CLOSED!=0
    }

    pub fn enter_play(&self){
        self.flags.fetch_or(PLAY,Ordering::Release);
    }

    pub(crate) fn playing(&self)->bool{
        self.flags.load(Ordering::Acquire)&PLAY!=0
    }

    pub(crate) fn close(&self){
        self.flags.fetch_or(CLOSED,Ordering::Release);
    }

    pub(crate) fn observe(&self,inbound:bool,outbound:bool){
        let flags=INITIALIZED|u8::from(inbound)*INBOUND|u8::from(outbound)*OUTBOUND;
        let mut old=self.flags.load(Ordering::Relaxed);
        while let Err(actual)=self.flags.compare_exchange_weak(old,old&(CLOSED|PLAY)|flags,Ordering::Release,Ordering::Relaxed){
            old=actual;
        }
    }
}
