use crate::vm::{Continuation, Execution, Fault, Result, Value};
use crate::{Plugins, Server};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const QUEUED: usize = 4096;
const ACTIVE: usize = 16;

#[derive(Clone, Copy)]
pub(super) enum Operation {
    Load { generate: bool },
    Generated,
}

struct Request {
    owner: usize,
    world: Value,
    index: usize,
    pos: (i32, i32),
    operation: Operation,
    future: Value,
}

struct Delivery {
    owner: usize,
    action: Value,
    state: Continuation,
    slices: usize,
}

#[derive(Default)]
pub(crate) struct ChunkQueue {
    regular: VecDeque<Request>,
    dispatch: usize,
    urgent: VecDeque<Request>,
    active: VecDeque<Request>,
    ready: VecDeque<Delivery>,
}

impl ChunkQueue {
    pub(in crate::api) fn remove(&mut self, owner: usize) {
        self.ready.retain(|delivery| delivery.owner != owner);
        for queue in [&mut self.regular, &mut self.urgent, &mut self.active] {
            queue.retain(|request| request.owner != owner);
        }
    }

    pub(in crate::api) fn roots(&self, roots: &mut Vec<Value>) {
        for delivery in &self.ready {
            roots.push(delivery.action);
            delivery.state.roots(roots);
        }
        for request in self.regular.iter().chain(&self.urgent).chain(&self.active) {
            roots.extend([request.world, request.future]);
        }
    }

    fn advance(&mut self) {
        while self.active.len() + self.ready.len() < ACTIVE {
            let request = if self.dispatch == 3 {
                self.regular.pop_front().or_else(|| self.urgent.pop_front())
            } else {
                self.urgent.pop_front().or_else(|| self.regular.pop_front())
            };
            let Some(request) = request else { break };
            self.dispatch = (self.dispatch + 1) % 4;
            self.active.push_back(request);
        }
    }
}

impl Execution<'_> {
    pub(super) fn request_chunk(
        &mut self,
        world: Value,
        index: usize,
        pos: (i32, i32),
        operation: Operation,
        urgent: bool,
        callback: Value,
    ) -> Result<Value> {
        let queue = &self.vm.bindings.chunks;
        if queue.regular.len() + queue.urgent.len() >= QUEUED {
            return Err(Fault::new(
                "java/util/concurrent/RejectedExecutionException",
                "chunk queue full",
            ));
        }
        let future = self.future()?;
        if callback != Value::Null {
            let destination = self.future()?;
            self.chain_future(future, destination, "thenAccept", callback, Value::Null)?;
        }
        let request = Request {
            owner: self.owner,
            world,
            index,
            pos,
            operation,
            future,
        };
        let queue = &mut self.vm.bindings.chunks;
        if urgent {
            queue.urgent.push_back(request);
        } else {
            queue.regular.push_back(request);
        }
        Ok(if callback == Value::Null {
            future
        } else {
            Value::Null
        })
    }

    pub(crate) fn queue_chunk_action(&mut self, action: Value) -> Result<()> {
        let queue = &mut self.vm.bindings.chunks.ready;
        if queue.len() >= QUEUED {
            return Err(Fault::new(
                "java/util/concurrent/RejectedExecutionException",
                "chunk completion queue full",
            ));
        }
        queue.push_back(Delivery {
            owner: self.owner,
            action,
            state: Continuation::default(),
            slices: 0,
        });
        Ok(())
    }
}

impl Plugins {
    pub(in crate::api) fn finish_chunks(&mut self, server: &mut dyn Server) {
        let deadline = Instant::now() + Duration::from_millis(12);
        self.bindings.chunks.advance();
        for _ in 0..self.bindings.chunks.active.len() {
            let Some(request) = self.bindings.chunks.active.pop_front() else {
                break;
            };
            if !self.plugins[request.owner].enabled
                || self.heap.field(request.future, "done").truth()
            {
                continue;
            }
            let (x, z) = request.pos;
            let generate = matches!(request.operation, Operation::Load { generate: true });
            let Some(loaded) = server.poll_chunk(request.index, x, z, generate) else {
                self.bindings.chunks.active.push_back(request);
                continue;
            };
            self.attempt(Some(server), request.owner, "async chunk", |exec| {
                exec.vm.heap.retain(&[request.world, request.future]);
                let chunk = match request.operation {
                    Operation::Generated => exec.boxed("java/lang/Boolean", loaded.into())?,
                    Operation::Load { .. } if loaded => exec.chunk_object(request.world, x, z)?,
                    Operation::Load { .. } => Value::Null,
                };
                exec.chunk_slice = Some(deadline);
                exec.finish_future(request.future, chunk, Value::Null)?;
                Ok(())
            });
        }
        for _ in 0..ACTIVE {
            if Instant::now() >= deadline {
                break;
            }
            let Some(mut delivery) = self.bindings.chunks.ready.pop_front() else {
                break;
            };
            if !self.plugins[delivery.owner].enabled {
                continue;
            }
            self.attempt_once(Some(server), delivery.owner, "chunk completion", |exec| {
                exec.chunk_slice = Some(deadline);
                exec.vm.heap.retain(&[delivery.action]);
                exec.resuming = std::mem::take(&mut delivery.state);
                let result = exec.virtual_call(delivery.action, "run", "()V", &[]);
                if let Some(state) = exec.suspended.take() {
                    delivery.slices += 1;
                    if delivery.slices > 512 || state.slots() > 32768 {
                        return Err(Fault::invalid("chunk completion exceeds execution limit"));
                    }
                    delivery.state = state;
                    exec.vm.bindings.chunks.ready.push_front(delivery);
                    return Ok(());
                }
                result.map(|_| ())
            });
        }
    }
}
