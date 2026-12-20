use crate::Platform;
use crate::vm::{Data,Execution,Result,Value};
use super::{Listener,REGISTERED};
use super::super::proxy::{CONTINUATION_TASK,HANDLER_REGISTRATION};

const MULTIMAP:&str="com/google/common/collect/ArrayListMultimap";

impl Execution<'_>{
    pub(super) fn registration_object(&mut self,owner:usize)->Result<Value>{
        let velocity=self.vm.plugins[owner].info.platform==Platform::Velocity;
        self.new_object(if velocity{HANDLER_REGISTRATION}else{REGISTERED})
    }

    pub(in crate::api) fn velocity_continuation(&mut self)->Result<Value>{
        let continuation=self.new_object(CONTINUATION_TASK)?;
        let future=match self.vm.bindings.events.firing.last().copied(){
            Some(Value::Null)=>{
                let future=self.future()?;
                if let Some(top)=self.vm.bindings.events.firing.last_mut(){*top=future;}
                future
            }
            Some(future)=>future,
            None=>self.future()?,
        };
        self.put(continuation,"future",future)?;
        Ok(continuation)
    }

    pub(in crate::api) fn velocity_handlers(&mut self)->Result<Value>{
        let mut view=self.vm.bindings.events.velocity_view;
        if view==Value::Null{
            view=self.allocate(MULTIMAP,Data::Map(Vec::new()))?;
            self.vm.bindings.events.velocity_view=view;
        }
        let mut groups=self.vm.bindings.events.handlers.keys().cloned().collect::<Vec<_>>();
        groups.sort();
        for group in groups{
            let registrations=self.vm.bindings.events.handlers[&group].iter().map(|entry|entry.registration).collect::<Vec<_>>();
            for registration in registrations{
                if self.vm.heap.class(registration)?!=HANDLER_REGISTRATION||self.vm.bindings.events.velocity_seen.contains(&registration){continue;}
                let known=self.vm.bindings.events.velocity_keys.iter().find(|entry|entry.0==group).map(|entry|entry.1);
                let key=match known{
                    Some(key)=>key,
                    None=>{
                        let key=self.vm.heap.class_object(self.owner,&group)?;
                        self.vm.bindings.events.velocity_keys.push((group.clone(),key));
                        key
                    }
                };
                self.multi_add(view,key,registration)?;
                self.vm.bindings.events.velocity_seen.push(registration);
            }
        }
        Ok(view)
    }

    pub(super) fn velocity_filter(&self,group:&str,handlers:&mut Vec<Listener>)->Result<()>{
        let events=&self.vm.bindings.events;
        let Some(&(_,key))=events.velocity_keys.iter().find(|entry|entry.0==group) else{return Ok(())};
        let live=self.multi_pairs(events.velocity_view)?.into_iter().filter(|entry|entry.0==key).map(|entry|entry.1).collect::<Vec<_>>();
        handlers.retain(|entry|!events.velocity_seen.contains(&entry.registration)||live.contains(&entry.registration));
        Ok(())
    }

    pub(in crate::api) fn fire_registrations(&mut self,future:Value,event:Value,offset:usize,registrations:Value)->Result<()>{
        let wanted=self.vm.heap.values(registrations)?.iter().skip(offset).copied().collect::<Vec<_>>();
        let handlers=wanted.iter().filter_map(|&registration|self.vm.bindings.events.handlers.values().flatten()
            .find(|entry|entry.registration==registration).cloned()).collect::<Vec<_>>();
        self.vm.bindings.events.firing.push(future);
        let result=self.run_handlers(&handlers,event,false);
        self.vm.bindings.events.firing.pop();
        result?;
        self.finish_future(future,event,Value::Null)?;
        Ok(())
    }
}
