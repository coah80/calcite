use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use calcite_archive::zip::ZipArchive;

pub fn is_setup(step:&str)->bool{
    matches!(step.split_once(' '),Some(("configure"|"seed"|"setting"|"raknet-config"|"nethernet-config"|"game-resource",_)))
}

fn invalid()->io::Error{ io::ErrorKind::InvalidInput.into() }

fn data_file(folder:&Path,relative:&str)->io::Result<PathBuf>{
    let path=Path::new(relative);
    if path.components().count()<2||path.components().any(|c|!matches!(c,Component::Normal(_)))||relative.contains('\\'){
        return Err(invalid());
    }
    let target=folder.join(path);
    fs::create_dir_all(target.parent().ok_or_else(invalid)?)?;
    Ok(target)
}

fn line(path:&Path,content:&str)->io::Result<()>{
    let mut file=fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file,"{content}")
}

fn setting(folder:&Path,jar:&str,file:&str,option:&str)->io::Result<()>{
    if Path::new(jar).file_name().and_then(|v|v.to_str())!=Some(jar)||!jar.ends_with(".jar")||jar.contains('\\'){return Err(invalid());}
    let target=data_file(folder,file)?;
    let content=if target.exists(){fs::read_to_string(&target)?}else{
        let name=target.file_name().and_then(|v|v.to_str()).ok_or_else(invalid)?;
        let archive=ZipArchive::open(&folder.join(jar)).map_err(io::Error::other)?;
        let resource=archive.entry(name).ok_or_else(invalid)?;
        String::from_utf8(archive.read_limited(resource,1<<20).map_err(io::Error::other)?).map_err(io::Error::other)?
    };
    let key=option.split_once(':').ok_or_else(invalid)?.0;
    let nested=key.split_once('.').filter(|_|!content.lines().any(|line|line.split_once(':').is_some_and(|(k,_)|k==key)));
    let mut section="";
    let mut found=false;
    let mut result=String::new();
    for line in content.lines(){
        if !line.starts_with(char::is_whitespace)&&let Some(header)=line.strip_suffix(':'){section=header;}
        let matches=line.split_once(':').is_some_and(|(k,_)|match nested{
            Some((parent,child))=>section==parent&&k.trim_start()==child&&k!=child,
            None=>k==key,
        });
        if matches{
            if found{return Err(invalid());}
            found=true;
            if let Some((parent,_))=nested{
                result.push_str(&line[..line.len()-line.trim_start().len()]);
                result.push_str(&option[parent.len()+1..]);
            }else{result.push_str(option);}
        }else{result.push_str(line);}
        result.push('\n');
    }
    if !found{return Err(io::Error::new(io::ErrorKind::InvalidInput,format!("no setting {key:?} in {file}")));}
    fs::write(target,result)
}

pub fn prepare(folder:&Path,setup:&[&str])->io::Result<()>{
    for step in setup{
        let (op,rest)=step.split_once(' ').ok_or_else(invalid)?;
        let (name,text)=rest.split_once(' ').ok_or_else(invalid)?;
        match op{
            "configure"=>line(&data_file(folder,&format!("{name}/config.yml"))?,text)?,
            "seed"=>line(&data_file(folder,name)?,text)?,
            "game-resource"=>{
                let jar=calcite_gamefiles::game_jar(folder.parent().ok_or_else(invalid)?);
                let (_,bytes)=calcite_gamefiles::cached(&jar).ok_or_else(||io::Error::other("missing verified game data"))?;
                let archive=ZipArchive::from_bytes(bytes).map_err(io::Error::other)?;
                let entry=archive.entry(text).ok_or_else(invalid)?;
                fs::write(data_file(folder,name)?,archive.read_limited(entry,1<<22).map_err(io::Error::other)?)?;
            }
            "setting"=>{
                let (file,option)=text.split_once(' ').ok_or_else(invalid)?;
                setting(folder,name,file,option)?;
            }
            _=>return Err(invalid())
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn setup_stays_below_a_plugin_folder(){
        for name in ["/tmp/example.txt","../outside.txt","A/../B.yml","file.jar","a\\b/other.txt"]{
            assert!(data_file(Path::new("."),name).is_err());
        }
    }
}
