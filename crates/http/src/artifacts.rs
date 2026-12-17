use std::io::{self, Read};

use sha2::{Digest, Sha512};

pub const LIBRARIES: &str = include_str!("../data/libraries.txt");

pub const CENTRAL:&str="https://maven-central.storage-download.googleapis.com/maven2/";

pub fn canonical_maven(url:&str)->std::borrow::Cow<'_,str>{
    if url.starts_with("https://repo.artillex-studios.com/releases/com/artillexstudios/"){return url.into();}
    if let Some(path)=url.strip_prefix("https://repo2.artillex-studios.com/releases/com/artillexstudios/"){
        return format!("https://repo.artillex-studios.com/releases/com/artillexstudios/{path}").into();
    }
    for prefix in [
        "https://repo1.maven.org/maven2/",
        "https://repo.maven.apache.org/maven2/",
        "https://repo.artillex-studios.com/releases/",
        "https://repo2.artillex-studios.com/releases/",
    ]{
        if let Some(path)=url.strip_prefix(prefix){return format!("{CENTRAL}{path}").into();}
    }
    url.into()
}

pub struct Library {
    pub name: &'static str,
    pub digest: &'static str,
    pub url: &'static str,
}

pub fn filename(name:&str,url:&str)->String{
    format!("{name}.{}",if url.ends_with(".pom"){"pom"}else{"jar"})
}

impl Library{
    pub fn filename(&self)->String{filename(self.name,self.url)}
}

pub fn library(url: &str) -> Option<Library> {
    LIBRARIES.lines().find_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let entry=Library{name:fields.next()?,digest:fields.next()?,url:fields.next()?};
        (entry.url == url).then_some(entry)
    })
}

pub fn maven_library(url: &str) -> Option<Library> {
    let canonical=canonical_maven(url);
    library(&canonical).or_else(||{
        let file=canonical.strip_suffix(".pom")?;
        library(&format!("{file}.jar"))?;
        let (path,name)=file.rsplit_once('/')?;
        let (parent,version)=path.rsplit_once('/')?;
        let (_,artifact)=parent.rsplit_once('/')?;
        let base=format!("{artifact}-{version}");
        if !name.strip_prefix(&base)?.starts_with('-'){return None;}
        library(&format!("{path}/{base}.pom"))
    })
}

pub fn library_digest(url: &str) -> Option<&'static str> {
    library(url).map(|entry|entry.digest)
}

pub fn verify(mut reader: impl Read, digest: &str) -> io::Result<bool> {
    if digest.len() != 128 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(false);
    }
    let mut hasher = Sha512::new();
    let mut block = [0; 16384];
    loop {
        let n = match reader.read(&mut block) {
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if n == 0 {
            break;
        }
        hasher.update(&block[..n]);
    }
    let actual = hasher.finalize();
    Ok(digest.as_bytes().chunks_exact(2).zip(actual).all(|(pair, byte)| {
        std::str::from_utf8(pair).ok().and_then(|s| u8::from_str_radix(s, 16).ok()) == Some(byte)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_canonical_hex_and_rejects_partial_or_malformed_digests() {
        let bytes = vec![17; 32777];
        let digest = Sha512::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        assert!(verify(bytes.as_slice(), &digest).unwrap());
        assert!(verify(bytes.as_slice(), &digest.to_ascii_uppercase()).unwrap());
        assert!(!verify(&bytes[..32776], &digest).unwrap());
        assert!(!verify(bytes.as_slice(), &digest[..127]).unwrap());
        assert!(!verify(bytes.as_slice(), &format!("+{}", &digest[1..])).unwrap());
    }

    #[test]
    fn pinned_catalog_has_unique_names_and_https_urls() {
        let mut names = std::collections::HashSet::new();
        let mut urls = std::collections::HashSet::new();
        for line in LIBRARIES.lines() {
            let parts = line.split_ascii_whitespace().collect::<Vec<_>>();
            let [name, hash, url, destination, dependencies @ ..] = parts.as_slice() else { panic!("bad library record") };
            assert!(std::path::Path::new(destination).components().all(|entry| matches!(entry, std::path::Component::Normal(_))));
            assert!(dependencies.iter().all(|dep|LIBRARIES.lines().any(|row|row.split_whitespace().next()==Some(*dep))));
            assert!(names.insert(*name) && urls.insert(*url));
            assert!(url.starts_with("https://") && !url.contains(['?', '#', '@']));
            assert!(hash.len() == 128 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_eq!(library_digest(url), Some(*hash));
        }
    }

    #[test]
    fn only_exact_downloads_match() {
        let url = LIBRARIES.lines().next().unwrap().split_ascii_whitespace().nth(2).unwrap();
        assert!(library_digest(url).is_some());
        assert_eq!(library_digest(&format!("{url}?q=1")), None);
        assert_eq!(library_digest(&url.replace("https:", "http:")), None);
        assert!(!verify(&b"other data"[..], library_digest(url).unwrap()).unwrap());
    }
}
