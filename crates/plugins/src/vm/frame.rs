use std::cmp::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ristretto_classfile::Method;
use ristretto_classfile::attributes::{ArrayType, Attribute, Instruction};

use super::links::Site;
use super::{Class, Data, Execution, Fault, Result, Value};

#[derive(Default)]
pub(crate) struct Continuation {
    pub delay:u64,
    budget:Option<(usize,usize)>,
    retry:bool,
    local:bool,
    frames:Vec<(usize,usize,Frame)>,
}

const BLOCK_LIMIT:Duration=Duration::from_secs(15);

impl Continuation {
    pub fn roots(&self,roots:&mut Vec<Value>){
        for (_,_,frame) in &self.frames{
            roots.extend(frame.locals.iter().chain(frame.stack.iter()).copied());
        }
    }

    pub fn slots(&self)->usize {
        self.frames.iter().map(|(_,_,frame)|frame.locals.capacity()+frame.stack.capacity()).sum()
    }

    pub(crate) fn is_resuming(&self) -> bool {
        !self.frames.is_empty()
    }
}

#[derive(Default)]
pub(super) struct Frame {
    locals: Vec<Value>,
    stack: Vec<Value>,
    pc: usize,
}

impl Frame {
    fn load(&self, slot: usize) -> Result<Value> {
        self.locals.get(slot).copied().ok_or_else(|| Fault::invalid("local index out of bounds"))
    }

    fn store(&mut self, slot: usize, value: Value) -> Result<()> {
        let target = self.locals.get_mut(slot).ok_or_else(|| Fault::invalid("local index out of bounds"))?;
        *target = value;
        Ok(())
    }

    fn increment(&mut self, slot: usize, amount: i32) -> Result<()> {
        self.store(slot, Value::Int(self.load(slot)?.int()?.wrapping_add(amount)))
    }

    fn pop(&mut self) -> Result<Value> {
        self.stack.pop().ok_or_else(|| Fault::invalid("empty operand stack"))
    }

    fn slots_below(&self, mut index: usize, mut slots: usize) -> Result<usize> {
        while slots != 0 {
            index = index.checked_sub(1).ok_or_else(|| Fault::invalid("operand stack underflow"))?;
            slots = slots.checked_sub(self.stack[index].slots())
                .ok_or_else(|| Fault::invalid("invalid wide operand"))?;
        }
        Ok(index)
    }

    fn duplicate(&mut self, slots: usize, below: usize) -> Result<()> {
        let first = self.slots_below(self.stack.len(), slots)?;
        let insert = self.slots_below(first, below)?;
        let copies = self.stack.len() - first;
        self.stack.extend_from_within(first..);
        self.stack[insert..].rotate_right(copies);
        Ok(())
    }

    fn argument_start(&self,count:usize)->Result<usize>{
        self.stack.len().checked_sub(count).ok_or_else(||Fault::invalid("missing arguments"))
    }

    fn numeric(&mut self, op: &Instruction) -> Result<Value> {
        use Instruction::*;
        use Value::{Double, Float, Int, Long};
        let b = self.pop()?;
        let unary = match op {
            Ineg => Int(b.int()?.wrapping_neg()),
            Lneg => Long(b.long()?.wrapping_neg()),
            Fneg => Float(-b.float()?),
            Dneg => Double(-b.double()?),
            I2l => Long(i64::from(b.int()?)),
            I2f => Float(b.int()? as f32),
            I2d => Double(f64::from(b.int()?)),
            L2i => Int(b.long()? as i32),
            L2f => Float(b.long()? as f32),
            L2d => Double(b.long()? as f64),
            F2i => Int(b.float()? as i32),
            F2l => Long(b.float()? as i64),
            F2d => Double(f64::from(b.float()?)),
            D2i => Int(b.double()? as i32),
            D2l => Long(b.double()? as i64),
            D2f => Float(b.double()? as f32),
            I2b => Int(b.int()? as i8 as i32),
            I2s => Int(b.int()? as i16 as i32),
            I2c => Int(b.int()? as u16 as i32),
            _ => return Self::binary(self.pop()?, b, op),
        };
        Ok(unary)
    }

    fn binary(a: Value, b: Value, op: &Instruction) -> Result<Value> {
        use Instruction::*;
        use Value::{Double, Float, Int, Long};
        if matches!(op, Idiv | Irem | Ldiv | Lrem) && matches!(b, Int(0) | Long(0)) {
            return Err(Fault::new("java/lang/ArithmeticException", "/ by zero"));
        }
        let compare = |order: Option<Ordering>| {
            let nan = if matches!(op, Fcmpg | Dcmpg) { Ordering::Greater } else { Ordering::Less };
            Int(order.unwrap_or(nan) as i32)
        };
        Ok(match op {
            Iadd | Ladd | Fadd | Dadd => a.sum(b)?,
            Isub => Int(a.int()?.wrapping_sub(b.int()?)),
            Imul => Int(a.int()?.wrapping_mul(b.int()?)),
            Idiv => Int(a.int()?.wrapping_div(b.int()?)),
            Irem => Int(a.int()?.wrapping_rem(b.int()?)),
            Iand => Int(a.int()? & b.int()?),
            Ior => Int(a.int()? | b.int()?),
            Ixor => Int(a.int()? ^ b.int()?),
            Ishl => Int(a.int()?.wrapping_shl(b.int()? as u32)),
            Ishr => Int(a.int()?.wrapping_shr(b.int()? as u32)),
            Iushr => Int((a.int()? as u32).wrapping_shr(b.int()? as u32) as i32),
            Lsub => Long(a.long()?.wrapping_sub(b.long()?)),
            Lmul => Long(a.long()?.wrapping_mul(b.long()?)),
            Ldiv => Long(a.long()?.wrapping_div(b.long()?)),
            Lrem => Long(a.long()?.wrapping_rem(b.long()?)),
            Land => Long(a.long()? & b.long()?),
            Lor => Long(a.long()? | b.long()?),
            Lxor => Long(a.long()? ^ b.long()?),
            Lshl => Long(a.long()?.wrapping_shl(b.int()? as u32)),
            Lshr => Long(a.long()?.wrapping_shr(b.int()? as u32)),
            Lushr => Long((a.long()? as u64).wrapping_shr(b.int()? as u32) as i64),
            Fsub => Float(a.float()? - b.float()?),
            Fmul => Float(a.float()? * b.float()?),
            Fdiv => Float(a.float()? / b.float()?),
            Frem => Float(a.float()? % b.float()?),
            Dsub => Double(a.double()? - b.double()?),
            Dmul => Double(a.double()? * b.double()?),
            Ddiv => Double(a.double()? / b.double()?),
            Drem => Double(a.double()? % b.double()?),
            Lcmp => compare(a.long()?.partial_cmp(&b.long()?)),
            Fcmpl | Fcmpg => compare(a.float()?.partial_cmp(&b.float()?)),
            Dcmpl | Dcmpg => compare(a.double()?.partial_cmp(&b.double()?)),
            _ => return Err(Fault::invalid(format!("unsupported instruction {op:?}"))),
        })
    }
}

fn primitive(ty: &ArrayType) -> &'static str {
    match ty {
        ArrayType::Boolean => "[Z",
        ArrayType::Char => "[C",
        ArrayType::Float => "[F",
        ArrayType::Double => "[D",
        ArrayType::Byte => "[B",
        ArrayType::Short => "[S",
        ArrayType::Int => "[I",
        ArrayType::Long => "[J",
    }
}

pub(crate) fn array_type(element: &str) -> String {
    if element.starts_with('[') { format!("[{element}") } else { format!("[L{element};") }
}

impl Execution<'_> {
    pub(crate) fn throwable(&self,value:Value)->Result<Fault>{
        let object = self.object(value)?;
        let mut error = Fault::new(&object.class, object.string().unwrap_or("plugin exception"));
        error.object = value;
        if let Ok(stack) = self.text(self.field(value,"stack")) {
            error.trace.extend(stack.lines().skip(1).take(12).map(|frame|frame.trim_start_matches("    at ").to_owned()));
        }
        let cause = self.field(value, "cause");
        if cause != Value::Null && let Ok(cause) = self.object(cause) {
            error.message.push_str(&format!(" (caused by {}: {})", cause.class, cause.string().unwrap_or_default()));
        }
        Ok(error)
    }

    pub(crate) fn exception_object(&mut self, error:Fault)->Result<Value>{
        if error.class.is_empty(){return Err(error);}
        if error.object!=Value::Null{return Ok(error.object);}
        let trace=self.string(error.to_string())?;
        let value=self.allocate(&error.class,Data::Text(error.message))?;
        self.put(value,"stack",trace)?;
        Ok(value)
    }

    pub(crate) fn caused_by(&mut self,class:&str,cause:Value)->Result<Fault>{
        let error=self.throwable(cause)?;
        let object=self.allocate(class,Data::Text(format!("{}: {}",error.class.replace('/',"."),error.message)))?;
        self.put(object,"cause",cause)?;
        self.throwable(object)
    }

    pub(crate) fn yield_chunk_work(&mut self)->Result<()> {
        if self.chunk_slice.is_some_and(|end|std::time::Instant::now()>=end) && !self.frames.is_empty() {
            self.suspended=Some(Continuation{delay:1,retry:true,..Continuation::default()});
            return Err(Fault::invalid("chunk callback suspended"));
        }
        Ok(())
    }

    pub(crate) fn yield_worker(&mut self)->Fault {
        let fault=self.pause_worker(1,true);
        if let Some(state)=&mut self.suspended {
            state.budget=Some((self.remaining,self.write_allowance));
        }
        fault
    }

    pub(crate) fn resume_worker(&mut self,mut state:Continuation,top_level:bool){
        if top_level&&let Some(budget)=state.budget.take(){
            (self.remaining,self.write_allowance)=budget;
        }
        self.resuming=state;
    }

    pub(crate) fn pause_worker(&mut self,delay:u64,retry:bool)->Fault {
        if self.active_worker().is_none() || self.frames.is_empty() {
            return Fault::new("java/lang/IllegalStateException","cannot block a synchronous server callback");
        }
        self.suspended=Some(Continuation{delay:delay.max(1),retry,..Continuation::default()});
        Fault::invalid("plugin task suspended")
    }

    pub(crate) fn wait_external(&mut self,delay:u64)->Fault {
        if self.active_worker().is_some() || self.frames.is_empty() {
            return self.pause_worker(delay,true);
        }
        self.suspended=Some(Continuation{delay:1,retry:true,local:true,..Continuation::default()});
        Fault::invalid("plugin task suspended")
    }

    fn block_in_place(&mut self,site:Site)->Result<()> {
        let now=Instant::now();
        let since=match self.blocked{Some((blocked,since)) if blocked==site=>since,_=>now};
        if now.duration_since(since)>=BLOCK_LIMIT {
            self.blocked=None;
            return Err(Fault::new("java/lang/IllegalStateException","cannot block a synchronous server callback"));
        }
        self.blocked=Some((site,since));
        self.charge(64)?;
        if !self.step_worker(0)? {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    pub(super) fn interpret(
        &mut self, class: &Arc<Class>, method: &Method, receiver: Option<Value>, args: &[Value],
    ) -> Result<Value> {
        let Some(Attribute::Code { max_stack, max_locals, code, exception_table, .. }) =
            method.attributes.iter().find(|a| matches!(a, Attribute::Code { .. }))
        else {
            return Err(Fault::missing(&class.signature(method)?));
        };
        if exception_table.is_empty()&&self.resuming.frames.is_empty()&&args.is_empty()&&*max_locals!=0&&*max_stack!=0
            &&let Some(object)=receiver
            &&let [Instruction::Aload_0,Instruction::Getfield(index),Instruction::Areturn|Instruction::Ireturn|Instruction::Lreturn|Instruction::Freturn|Instruction::Dreturn]=code.as_slice()
            &&let Some(result)=self.linked_field(Site::new(class,*index),Some(object),None){
            self.charge(3)?;
            return result.map_err(|fault|fault.at(1));
        }
        let method_index=self.frames.last().ok_or_else(||Fault::invalid("missing call frame"))?.1;
        let (resumed, mut frame) = if let Some((slot, index, frame)) = self.resuming.frames.pop() {
            if (slot, index) != (class.slot, method_index) {
                return Err(Fault::invalid("resumed call target changed"));
            }
            (true, frame)
        } else {
            let mut frame = self.free_frames.pop().unwrap_or_default();
            frame.locals.clear();
            frame.locals.resize(usize::from(*max_locals), Value::Null);
            frame.stack.clear();
            frame.stack.reserve(usize::from(*max_stack).min(128));
            frame.pc = 0;
            (false, frame)
        };
        let result = (|| -> Result<Value> {
            if !resumed {
                let mut index = 0;
                for argument in receiver.into_iter().chain(args.iter().copied()) {
                    frame.store(index, argument)?;
                    index += argument.slots();
                }
            }
            loop {
            let pc = frame.pc;
            self.charge(1).map_err(|e|e.at(pc))?;
            let op = code.get(pc).ok_or_else(|| Fault::invalid("program counter outside method"))?;
            frame.pc += 1;
            let cached=match *op{
                Instruction::Getfield(index)|Instruction::Putfield(index)|Instruction::Getstatic(index)|Instruction::Putstatic(index)=>{
                    let instance=matches!(op,Instruction::Getfield(_)|Instruction::Putfield(_));
                    let writing=matches!(op,Instruction::Putstatic(_)|Instruction::Putfield(_));
                    let start=frame.argument_start(usize::from(instance)+usize::from(writing))?;
                    let receiver=instance.then(||frame.stack[start]);
                    let write=writing.then(||frame.stack[start+usize::from(instance)]);
                    self.linked_field(Site::new(class,index),receiver,write).map(|value|{
                        frame.stack.truncate(start);
                        value.map(|v|{
                            if !writing{frame.stack.push(v);}
                            None
                        })
                    })
                }
                _=>None,
            };
            let step=if let Some(result)=cached{result}else{
            let scope=self.vm.heap.scope();
            if matches!(op,Instruction::Invokevirtual(_)|Instruction::Invokespecial(_)|Instruction::Invokestatic(_)|
                Instruction::Invokeinterface(_,_)|Instruction::Invokedynamic(_)|Instruction::New(_)|Instruction::Getstatic(_)|
                Instruction::Putstatic(_)|Instruction::Getfield(_)|Instruction::Putfield(_)){
                self.vm.heap.retain(&frame.locals);
                self.vm.heap.retain(&frame.stack);
                if self.vm.heap.pressure(){
                    for &(key,value) in &self.bindings{self.vm.heap.retain(&[key,value]);}
                    self.vm.collect();
                }
            }
            let step=self.step(class,&mut frame,op);
            self.vm.heap.leave(scope);
            step
            };
            if let Some(suspended)=self.suspended.as_mut(){
                if !matches!(op,Instruction::Invokevirtual(_)|Instruction::Invokespecial(_)|Instruction::Invokestatic(_)|Instruction::Invokeinterface(_,_)) {
                    self.suspended=None;
                    return Err(Fault::invalid("cannot suspend during class initialization"));
                }
                suspended.frames.push((class.slot,method_index,std::mem::take(&mut frame)));
                return Err(Fault::invalid("plugin task suspended"));
            }
            match step {
                Ok(Some(value)) => return Ok(value),
                Ok(None) if frame.stack.len() > usize::from(*max_stack) => {
                    return Err(Fault::invalid("operand stack overflow"));
                }
                Ok(None) => {}
                Err(error) if error.class.is_empty() => return Err(error.at(pc)),
                Err(error) => {
                    let mut handler = None;
                    for entry in exception_table {
                        if !entry.range_pc.contains(&(pc as u16)) {
                            continue;
                        }
                        if entry.catch_type == 0
                            || self.vm.classes.is_a(class.owner, &error.class, class.class_name(entry.catch_type)?)?
                        {
                            handler = Some(entry.handler_pc);
                            break;
                        }
                    }
                    let Some(handler) = handler else { return Err(error.at(pc)) };
                    if std::env::var_os("CALCITE_TRACE_JAR").is_some() {
                        eprintln!("INTERCEPTED {} (instruction {pc}) {error}", class.signature(method)?);
                    }
                    let mut error=error;
                    if error.object==Value::Null{
                        error.trace.push(format!("{} (instruction {pc})",class.signature(method)?));
                    }
                    let exception=self.exception_object(error)?;
                    frame.stack.clear();
                    frame.stack.push(exception);
                    frame.pc = usize::from(handler);
                }
            }
        }
        })();
        if self.suspended.is_none()
            && self.free_frames.len() < 64
            && (frame.locals.capacity() > 0 || frame.stack.capacity() > 0)
            && frame.locals.capacity() <= 64
            && frame.stack.capacity() <= 64
        {
            frame.locals.clear();
            frame.stack.clear();
            self.free_frames.push(frame);
        }
        result
    }

    fn step(&mut self, class: &Class, f: &mut Frame, op: &Instruction) -> Result<Option<Value>> {
        use Instruction::*;
        use Value::{Double, Float, Int, Long, Null};
        match *op {
            Nop => {}
            Aconst_null => f.stack.push(Null),
            Iconst_m1 | Iconst_0 | Iconst_1 | Iconst_2 | Iconst_3 | Iconst_4 | Iconst_5 =>
                f.stack.push(Int(i32::from(op.code()) - 3)),
            Lconst_0 | Lconst_1 => f.stack.push(Long(i64::from(op.code() - 9))),
            Fconst_0 | Fconst_1 | Fconst_2 => f.stack.push(Float(f32::from(op.code() - 11))),
            Dconst_0 | Dconst_1 => f.stack.push(Double(f64::from(op.code() - 14))),
            Bipush(i) => f.stack.push(Int(i32::from(i))),
            Sipush(i) => f.stack.push(Int(i32::from(i))),
            Ldc(i) => f.stack.push(self.constant(class, u16::from(i))?),
            Ldc_w(i) | Ldc2_w(i) => f.stack.push(self.constant(class, i)?),
            Iload(i) | Lload(i) | Fload(i) | Dload(i) | Aload(i) => f.stack.push(f.load(i.into())?),
            Iload_w(i) | Lload_w(i) | Fload_w(i) | Dload_w(i) | Aload_w(i) => f.stack.push(f.load(i.into())?),
            _ if (26..=45).contains(&op.code()) => f.stack.push(f.load(usize::from((op.code() - 26) % 4))?),
            Istore(i) | Lstore(i) | Fstore(i) | Dstore(i) | Astore(i) => {
                let value = f.pop()?;
                f.store(i.into(), value)?;
            }
            Istore_w(i) | Lstore_w(i) | Fstore_w(i) | Dstore_w(i) | Astore_w(i) => {
                let value = f.pop()?;
                f.store(i.into(), value)?;
            }
            _ if (59..=78).contains(&op.code()) => {
                let value = f.pop()?;
                f.store(usize::from((op.code() - 59) % 4), value)?;
            }
            Iinc(i, n) => f.increment(i.into(), n.into())?,
            Iinc_w(i, n) => f.increment(i.into(), n.into())?,
            Pop | Pop2 => {
                let start = f.slots_below(f.stack.len(), if *op == Pop { 1 } else { 2 })?;
                f.stack.truncate(start);
            }
            Dup | Dup_x1 | Dup_x2 | Dup2 | Dup2_x1 | Dup2_x2 => {
                let mode = usize::from(op.code() - Dup.code());
                f.duplicate(1 + mode / 3, mode % 3)?;
            }
            Swap => {
                let b = f.pop()?;
                let a = f.pop()?;
                f.stack.extend([b, a]);
            }
            Ifeq(target) | Ifne(target) | Iflt(target) | Ifge(target) | Ifgt(target) | Ifle(target)
            | If_icmpeq(target) | If_icmpne(target) | If_icmplt(target) | If_icmpge(target)
            | If_icmpgt(target) | If_icmple(target) => {
                let b = if op.code() >= 159 { f.pop()?.int()? } else { 0 };
                let a = f.pop()?.int()?;
                let take = match op {
                    Ifeq(_) | If_icmpeq(_) => a == b,
                    Ifne(_) | If_icmpne(_) => a != b,
                    Iflt(_) | If_icmplt(_) => a < b,
                    Ifge(_) | If_icmpge(_) => a >= b,
                    Ifgt(_) | If_icmpgt(_) => a > b,
                    _ => a <= b,
                };
                if take { f.pc = target.into(); }
            }
            If_acmpeq(target) | If_acmpne(target) | Ifnull(target) | Ifnonnull(target) => {
                let b = if matches!(op, Ifnull(_) | Ifnonnull(_)) { Null } else { f.pop()? };
                if (f.pop()? == b) == matches!(op, If_acmpeq(_) | Ifnull(_)) {
                    f.pc = target.into();
                }
            }
            Goto(t) | Jsr(t) => {
                if matches!(op, Jsr(_)) { f.stack.push(Int(f.pc as i32)); }
                f.pc = t.into();
            }
            Goto_w(t) | Jsr_w(t) => {
                if matches!(op, Jsr_w(_)) { f.stack.push(Int(f.pc as i32)); }
                f.pc = t as usize;
            }
            Ret(i) => f.pc = f.load(i.into())?.int()? as usize,
            Ret_w(i) => f.pc = f.load(i.into())?.int()? as usize,
            Tableswitch(ref table) => {
                let index = f.pop()?.int()?.wrapping_sub(table.low) as usize;
                let delta = table.offsets.get(index).copied().unwrap_or(table.default);
                f.pc = (f.pc - 1).wrapping_add_signed(delta as isize);
            }
            Lookupswitch(ref table) => {
                let key = f.pop()?.int()?;
                let delta = table.pairs.get(&key).copied().unwrap_or(table.default);
                f.pc = (f.pc - 1).wrapping_add_signed(delta as isize);
            }
            Return => return Ok(Some(Null)),
            Ireturn | Lreturn | Dreturn | Freturn | Areturn => return f.pop().map(Some),
            Getstatic(i) | Putstatic(i) => {
                let member = class.member(i)?;
                let write = matches!(op, Putstatic(_)).then(|| f.pop()).transpose()?;
                let value = self.static_field_at(Some(Site::new(class,i)),member, write)?;
                if write.is_none() { f.stack.push(value); }
            }
            Getfield(i) | Putfield(i) => {
                let member = class.member(i)?;
                let write = matches!(op, Putfield(_)).then(|| f.pop()).transpose()?;
                let this = f.pop()?;
                let value = self.instance_field_at(Some(Site::new(class,i)),member, this, write)?;
                if write.is_none() { f.stack.push(value); }
            }
            Invokevirtual(i) | Invokestatic(i) | Invokespecial(i) | Invokeinterface(i, _) => {
                let instance = !matches!(op, Invokestatic(_));
                let exact = matches!(op, Invokespecial(_));
                let site = Site::new(class, i);
                let (start, is_void, result) = if let Some(arity) = self.vm.classes.links.fast_bytecode_arity(site, exact) {
                    let start = f.argument_start(arity + usize::from(instance))?;
                    let fast_target = if instance {
                        let this = f.stack[start];
                        let object = self.object(this)?;
                        if !matches!(object.data, Data::Lambda(..))
                            && (exact || &*object.class != crate::java::proxy::PROXY)
                        {
                            let (owner, receiver) = if exact {
                                (self.owner, None)
                            } else {
                                (object.owner, Some(&*object.class))
                            };
                            self.vm.classes.links.fast_bytecode(site, owner, receiver, exact)
                        } else {
                            None
                        }
                    } else {
                        self.vm.classes.links.fast_bytecode(site, self.owner, None, false)
                    };
                    if let Some((target, method_index, is_void)) = fast_target {
                        let this = if instance { f.stack[start] } else { Null };
                        let args = &f.stack[start + usize::from(instance)..];
                        let result = self.execute_fast(&target, method_index, this, args, !instance);
                        (start, is_void, result)
                    } else {
                        let member = class.member(i)?;
                        let receiver = instance.then(|| f.stack[start]);
                        let args = &f.stack[start + usize::from(instance)..];
                        let result = self.invoke_at(Some(site), member, receiver, args, exact);
                        (start, member.result() == "V", result)
                    }
                } else {
                    let member = class.member(i)?;
                    let start = f.argument_start(self.vm.classes.links.arity(site, member) + usize::from(instance))?;
                    let receiver = instance.then(|| f.stack[start]);
                    let args = &f.stack[start + usize::from(instance)..];
                    let result = self.invoke_at(Some(site), member, receiver, args, exact);
                    (start, member.result() == "V", result)
                };
                if let Some(pause) = &self.suspended {
                    if pause.local {
                        self.suspended = None;
                        self.block_in_place(site)?;
                        f.pc -= 1;
                    } else if pause.retry || !pause.frames.is_empty() {
                        f.pc -= 1;
                    } else {
                        f.stack.truncate(start);
                    }
                    return Ok(None);
                }
                if self.blocked.is_some_and(|(blocked, _)| blocked == site) {
                    self.blocked = None;
                }
                self.resuming.frames.clear();
                f.stack.truncate(start);
                let result = result?;
                if !is_void {
                    f.stack.push(result);
                }
            }
            Invokedynamic(i) => {
                let (&bootstrap, &index) = class.file.constant_pool.try_get_invoke_dynamic(i)?;
                let site = class.named(&class.name, index)?;
                let start=f.argument_start(site.arguments().count())?;
                let method=self.frames.last().map_or(0,|frame|frame.1);
                let result=self.dynamic(class,bootstrap,site,&f.stack[start..],(method,f.pc-1))?;
                f.stack.truncate(start);
                if site.result() != "V" { f.stack.push(result); }
            }
            New(i) => f.stack.push(self.new_object(class.class_name(i)?)?),
            Newarray(ref ty) => {
                let n = f.pop()?;
                f.stack.push(self.array(primitive(ty), &[n])?);
            }
            Anewarray(i) => {
                let n = f.pop()?;
                f.stack.push(self.array(&array_type(class.class_name(i)?), &[n])?);
            }
            Multianewarray(i, dims) => {
                let start=f.argument_start(dims.into())?;
                let lengths=f.stack.split_off(start);
                f.stack.push(self.array(class.class_name(i)?, &lengths)?);
            }
            Arraylength => {
                let array = f.pop()?;
                f.stack.push(Int(self.object(array)?.data.array_len()? as i32));
            }
            Iaload | Laload | Faload | Daload | Aaload | Baload | Caload | Saload => {
                let index = f.pop()?.int()? as usize;
                let array = f.pop()?;
                f.stack.push(self.object(array)?.data.array_get(index)?);
            }
            Iastore | Lastore | Fastore | Dastore | Aastore | Bastore | Castore | Sastore => {
                let value = f.pop()?;
                let index = f.pop()?.int()? as usize;
                let array = f.pop()?;
                let value=match op{
                    Castore=>Int(value.int()? as u16 as i32),
                    Sastore=>Int(value.int()? as i16 as i32),
                    Bastore if self.vm.heap.class(array)?=="[Z"=>Int(value.int()?&1),
                    _=>value
                };
                self.object_mut(array)?.data.array_set(index,value)?;
            }
            Checkcast(i) | Instanceof(i) => {
                let value = f.pop()?;
                let target = class.class_name(i)?;
                let matches = self.is_instance(value, target)?;
                if matches!(op, Instanceof(_)) {
                    f.stack.push(Value::from(matches));
                } else if matches || value == Null {
                    f.stack.push(value);
                } else {
                    let source = self.vm.heap.class(value)?;
                    return Err(Fault::new("java/lang/ClassCastException", format!("{source} to {target}")));
                }
            }
            Monitorenter | Monitorexit => { self.object(f.pop()?)?; }
            Athrow => {
                let value = f.pop()?;
                return Err(self.throwable(value)?);
            }
            _ => {
                let value = f.numeric(op)?;
                f.stack.push(value);
            }
        }
        Ok(None)
    }

    pub fn array(&mut self, class: &str, sizes: &[Value]) -> Result<Value> {
        let Some((first, rest)) = sizes.split_first() else {
            return Err(Fault::invalid("array missing size"));
        };
        let element = class.strip_prefix('[').ok_or_else(|| Fault::invalid("invalid array type"))?;
        let count = usize::try_from(first.int()?)
            .map_err(|_| Fault::new("java/lang/NegativeArraySizeException", class))?;
        let packed=matches!(element,"B"|"Z");
        let scalar=super::arrays::PackedArray::width(class);
        let size=count.saturating_mul(if packed{1}else{scalar.unwrap_or(size_of::<Value>())});
        if sizes.len()>64||size>crate::archive::MAX_ENTRY||(packed||scalar.is_some())&&!rest.is_empty(){
            return Err(Fault::invalid("plugin array too large"));
        }
        self.charge(size.div_ceil(size_of::<Value>()))?;
        if packed{return self.allocate(class,Data::Bytes(vec![0;count]));}
        let data=if let Some(data)=super::arrays::PackedArray::zeroed(class,count){Data::PackedArray(data)}
            else{Data::Values(vec![Value::zero(element);count])};
        let array=self.allocate(class,data)?;
        if !rest.is_empty(){
            for i in 0..count{
                let child=self.array(element,rest)?;
                self.object_mut(array)?.data.array_set(i,child)?;
            }
        }
        Ok(array)
    }
}
