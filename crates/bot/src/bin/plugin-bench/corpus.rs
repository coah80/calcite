use std::collections::BTreeMap;
use std::fs::{self,File};
use std::io::{self,Write};
use std::path::{Path,PathBuf};
use std::time::Duration;

use calcite_http::artifacts;

pub struct Plugin {
    pub name: &'static str,
    digest: &'static str,
    pub(super) url: &'static str,
    pub destination:Option<&'static str>,
    pub dependencies: Vec<&'static str>,
    pub checks:Vec<&'static str>,
}

pub fn manifest() -> BTreeMap<&'static str,Plugin> {
    let inputs=[(include_str!("corpus.txt"),false),(include_str!("expansions.txt"),true),(artifacts::LIBRARIES,true)];
    inputs.into_iter().flat_map(|(source,extension)|source.lines().filter(|s|!s.is_empty()).map(move |line|{
        let mut columns=line.split(" | ");
        let mut fields=columns.next().expect("artifact").split_ascii_whitespace();
        let name = fields.next().expect("plugin name");
        let digest = fields.next().expect("plugin SHA-512");
        let url = fields.next().expect("plugin URL");
        let destination=if extension{Some(fields.next().expect("expansion path"))}else{None};
        (name,Plugin{name,digest,url,destination,dependencies:fields.collect(),checks:columns.collect()})
    })).collect()
}

impl Plugin {
    fn path(&self,dir:&Path) -> PathBuf {
        if self.destination.is_some_and(|path| path.ends_with(".mcpack")) {
            return dir.join(format!("{}.mcpack", self.name));
        }
        dir.join(artifacts::filename(self.name,self.url))
    }

    pub(super) fn verify(&self,reader: impl io::Read) -> Result<(),String> {
        if artifacts::verify(reader,self.digest).map_err(|e|e.to_string())? {
            Ok(())
        } else {
            Err(format!("SHA-512 mismatch for {}",self.name))
        }
    }

    pub fn verified(&self, dir:&Path) -> Result<PathBuf,String> {
        let path = self.path(dir);
        let file = File::open(&path).map_err(|e| format!("{} ({e})",path.display()))?;
        self.verify(file)?;
        Ok(path)
    }

    pub fn fetch(&self,dir:&Path) -> Result<(),String> {
        let path = self.path(dir);
        if path.try_exists().map_err(|e|e.to_string())? {
            self.verified(dir)?;
            return Ok(());
        }
        fs::create_dir_all(dir).map_err(|e|e.to_string())?;
        let mut response = calcite_http::direct(Duration::from_secs(90))
            .get(self.url).call().map_err(|e|e.to_string())?;
        if !response.status().is_success() {
            return Err(format!("{} returned {}", self.url, response.status()));
        }
        let bytes = response.body_mut().with_config().limit(64<<20)
            .read_to_vec().map_err(|e|e.to_string())?;
        self.verify(bytes.as_slice())?;
        let mut file=File::create_new(&path).map_err(|e|e.to_string())?;
        if let Err(e) = file.write_all(&bytes) {
            drop(file);
            let _=fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_manifest() {
        let plugins = manifest();
        assert_eq!(plugins.len(),include_str!("corpus.txt").lines().count()+include_str!("expansions.txt").lines().count()+artifacts::LIBRARIES.lines().count());
        for plugin in plugins.values() {
            assert!(plugin.name.bytes().all(|b|b.is_ascii_alphanumeric() || b == b'-'));
            assert_eq!(plugin.digest.len(),128);
            assert!(plugin.digest.bytes().all(|b|b.is_ascii_hexdigit()));
            if let Some(path)=plugin.destination{
                if plugin.name.starts_with("lib-"){
                    assert_eq!(artifacts::library_digest(plugin.url),Some(plugin.digest));
                    assert!(plugin.url.starts_with("https://")&&(plugin.url.ends_with(".jar")||plugin.url.ends_with(".pom")));
                }else if plugin.name.starts_with("exp-"){
                    assert!(plugin.url.starts_with("https://supa.placeholderapi.com/storage/v1/object/public/expansions/"));
                }else{
                    assert!(plugin.url.starts_with(&format!("https://download.geysermc.org/v2/projects/{}/versions/", plugin.name)));
                    assert!(path.ends_with(".jar") || path.ends_with(".mcpack"));
                }
                assert!(Path::new(path).components().all(|c|matches!(c,std::path::Component::Normal(_))));
            }else{assert!(plugin.url.starts_with("https://cdn.modrinth.com/data/")||plugin.url.starts_with("https://repo.essentialsx.net/snapshots/net/essentialsx/")||plugin.url.starts_with("https://download.geysermc.org/v2/projects/"));}
            for required in &plugin.dependencies {
                assert!(plugins.contains_key(required));
            }
        }
    }
}
