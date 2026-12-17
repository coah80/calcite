use crate::java::arg;
use crate::vm::{Execution,Fault,Result,Value};

fn invalid(message:impl Into<String>)->Fault{
    Fault::new("java/lang/IllegalArgumentException",message)
}

fn expand(mut template:&str, sender:&str, args:&[&str])->Result<String>{
    let mut line=String::new();
    let mut append=|s:&str|->Result<()>{
        if line.len()+s.len()>32_767{return Err(invalid("Alias expands to more than 32767 bytes"));}
        line.push_str(s);
        Ok(())
    };
    while let Some((prefix,rest))=template.split_once('$'){
        if let Some(text)=prefix.strip_suffix('\\'){
            append(text)?;
            append("$")?;
            template=rest;
            continue;
        }
        append(prefix)?;
        if let Some(rest)=rest.strip_prefix("sender"){
            append(sender)?;
            template=rest;
            continue;
        }
        let required=rest.starts_with('$');
        let tail=rest.strip_prefix('$').unwrap_or(rest);
        let digits=tail.bytes().take_while(u8::is_ascii_digit).count();
        let n=tail[..digits].parse::<usize>().ok().and_then(|n|n.checked_sub(1)).ok_or_else(||invalid("Invalid replacement token"))?;
        template=&tail[digits..];
        let multiple=template.starts_with('-');
        if multiple{template=&template[1..];}
        if let Some(argument)=args.get(n){
            append(argument)?;
            if multiple{
                for value in &args[n+1..]{append(" ")?;append(value)?;}
            }
        }else if required{
            return Err(invalid(format!("Missing required argument {}",n+1)));
        }
    }
    append(template)?;
    Ok(line)
}

impl Execution<'_>{
    pub(super) fn alias_command(&mut self,this:Value,method:&str,args:&[Value])->Result<Value>{
        let sender=arg(args,0)?;
        let name=self.virtual_call(sender,"getName","()Ljava/lang/String;",&[])?;
        let parameters=self.vm.heap.values(arg(args,2)?)?;
        let words=parameters.iter().map(|&arg|self.text(arg)).collect::<Result<Vec<_>>>()?;
        let build=|format|expand(self.text(format)?,self.text(name)?,&words);
        if method=="buildCommand"{
            let command=build(arg(args,1)?)?;
            return self.string(command);
        }
        let formats=self.vm.heap.values(self.field(this,"formatStrings"))?;
        let mut total=0;
        let mut commands=Vec::with_capacity(formats.len());
        for &format in formats.iter(){
            let line=match build(format){
                Ok(line)=>line,
                Err(e)=>{
                    let from=self.as_sender(sender).ok_or_else(Fault::null)?;
                    self.server_mut()?.send(from,&e.message);
                    return Ok(false.into());
                }
            };
            total+=line.len();
            if total>1<<20{return Err(invalid("Alias expansion exceeds 1 MiB"));}
            commands.push(line);
        }
        self.charge(total)?;
        let from=self.as_sender(sender).ok_or_else(Fault::null)?;
        let mut handled=false;
        for command in commands{handled|=self.dispatch_command(from,&command)?;}
        Ok(handled.into())
    }
}

#[cfg(test)]
mod tests{
    use super::expand;

    #[test]
    fn indexed_arguments_sender_and_escaping(){
        let words=["a","b","c"];
        assert_eq!(expand("tell $sender $$2- $1 $4", "Alex",&words).unwrap(),"tell Alex b c a ");
        assert_eq!(expand("tell $sender $$1 \\$2", "Sam",&["$sender","b"]).unwrap(),"tell Sam $sender $2");
        assert!(expand("say $$4-","Sam",&words).is_err());
        assert!(expand("say $0","Sam",&words).is_err());
        assert!(expand("$1$1","Sam",&[&"x".repeat(17_000)]).is_err());
    }
}
