use std::fs;
use std::time::{SystemTime, Duration, UNIX_EPOCH};

use super::{Execution, Fault, Member, Result, Value, FILES, FILE_STORE, arg};

const BASIC: &str = "java/nio/file/attribute/BasicFileAttributes";
pub(super) const BASIC_VIEW: &str = "java/nio/file/attribute/BasicFileAttributeView";
const TIME: &str = "java/nio/file/attribute/FileTime";
const PERMISSION: &str = "java/nio/file/attribute/PosixFilePermission";
const PERMISSIONS: [(&str, u32); 9] = [
    ("OWNER_READ", 0o400), ("OWNER_WRITE", 0o200), ("OWNER_EXECUTE", 0o100),
    ("GROUP_READ", 0o040), ("GROUP_WRITE", 0o020), ("GROUP_EXECUTE", 0o010),
    ("OTHERS_READ", 0o004), ("OTHERS_WRITE", 0o002), ("OTHERS_EXECUTE", 0o001),
];

fn supported_view(view: &str) -> bool {
    matches!(view, BASIC_VIEW | "basic")
        || cfg!(unix) && matches!(view, "java/nio/file/attribute/PosixFileAttributeView" | "posix")
}

#[cfg(unix)]
fn file_mode(path: &std::path::Path) -> std::io::Result<u32> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::metadata(path)?.permissions().mode() & 0o777)
}

#[cfg(unix)]
fn set_mode(path: &std::path::Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o755))
}

#[cfg(not(unix))]
fn file_mode(_: &std::path::Path) -> std::io::Result<u32> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

#[cfg(not(unix))]
fn set_mode(_: &std::path::Path, _: u32) -> std::io::Result<()> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

pub(super) fn millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or_else(|err| -(err.duration().as_millis() as i64), |d| d.as_millis() as i64)
}

#[cfg(unix)]
pub(super) fn executable(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
pub(super) fn executable(meta: &fs::Metadata) -> bool {
    meta.is_file()
}

fn unsupported_posix() -> Fault {
    Fault::new("java/lang/UnsupportedOperationException", "POSIX file attributes are unavailable")
}

fn refused() -> std::io::Error {
    std::io::Error::from(std::io::ErrorKind::PermissionDenied)
}

#[cfg(unix)]
pub(super) fn set_permission(path: &std::path::Path, operation: &str, enable: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let owner = match operation {
        "setWritable" => 0o200,
        "setReadable" => 0o400,
        _ if enable => return Err(refused()),
        _ => 0o100,
    };
    let mut permissions = fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(if enable { mode | owner } else { mode & !(owner | owner >> 3 | owner >> 6) });
    fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
pub(super) fn set_permission(path: &std::path::Path, operation: &str, enable: bool) -> std::io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    match operation {
        "setWritable" => permissions.set_readonly(!enable),
        "setReadable" if enable => return Ok(()),
        _ => return Err(refused()),
    }
    fs::set_permissions(path, permissions)
}

impl Execution<'_> {
    pub(super) fn file_attributes(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Long,Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            ("java/nio/file/attribute/PosixFilePermissions","fromString")=>{
                let mode=self.text(first()?)?.as_bytes().to_vec();
                let bad=||Fault::new("java/lang/IllegalArgumentException","invalid POSIX permissions");
                if mode.len()!=9{return Err(bad());}
                let mut permissions=Vec::new();
                for (i,c) in mode.into_iter().enumerate(){
                    if c==b'-'{continue;}
                    if c!=b"rwx"[i%3]{return Err(bad());}
                    let who=["OWNER","GROUP","OTHERS"][i/3];
                    let op=["READ","WRITE","EXECUTE"][i%3];
                    permissions.push(self.named(PERMISSION,&format!("{who}_{op}"))?);
                }
                self.set(permissions)?
            }
            (FILE_STORE, "supportsFileAttributeView") => supported_view(self.text(first()?)?).into(),
            (FILES, "getFileAttributeView") => {
                if self.text(arg(args,1)?)? != BASIC_VIEW { return Ok(Some(Null)); }
                let view = self.new_object(BASIC_VIEW)?;
                self.put(view, "path", first()?)?;
                view
            }
            (BASIC_VIEW, "name") => self.string("basic")?,
            (BASIC_VIEW, "readAttributes") => {
                let ty = self.string(BASIC)?;
                return self.file_attributes(Member::new(FILES,"readAttributes","(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/BasicFileAttributes;"), Null, &[self.field(this,"path"),ty]);
            }
            (FILES, "getPosixFilePermissions") => {
                let (path, _) = self.metadata_path(first()?)?;
                let mode = file_mode(&path).map_err(|_| unsupported_posix())?;
                let mut permissions = Vec::new();
                for (name, bit) in PERMISSIONS {
                    if mode & bit != 0 { permissions.push(self.named(PERMISSION, name)?); }
                }
                self.set(permissions)?
            }
            (FILES, "setPosixFilePermissions") => {
                let path = self.file_path(first()?)?;
                let mut mode = 0;
                for permission in self.iterable_items(arg(args, 1)?)? {
                    let name = self.text(permission)?;
                    mode |= PERMISSIONS.iter().find(|(known, _)| *known == name).map(|(_, bit)| *bit)
                        .ok_or_else(|| Fault::new("java/lang/ClassCastException", "invalid POSIX permission"))?;
                }
                set_mode(&path, mode).map_err(|error| match error.kind() {
                    std::io::ErrorKind::Unsupported => unsupported_posix(),
                    _ => error.into(),
                })?;
                first()?
            }
            (FILES, "setLastModifiedTime") => {
                let path = self.file_path(first()?)?;
                let time = self.field(arg(args,1)?, "millis").long()?;
                let diff = Duration::from_millis(time.unsigned_abs());
                let when = if time < 0 { UNIX_EPOCH.checked_sub(diff) } else { UNIX_EPOCH.checked_add(diff) };
                fs::File::open(path)?.set_modified(when.ok_or_else(|| Fault::invalid("invalid file time"))?)?;
                first()?
            }
            (FILES, _) => {
                let target=first()?;
                let system=self.field(target,super::archive::PROVIDER);
                let (path, _) = self.metadata_path(if system==Null{target}else{self.field(system,"archiveFile")})?;
                let meta = fs::metadata(path)?;
                let (directory,file,link,size)=if system==Null {
                    (meta.is_dir(),meta.is_file(),meta.is_symlink(),meta.len() as i64)
                }else{
                    let directory=self.archive_directory_flag(system,target)?;
                    let size=if directory{0}else{self.read_path(target)?.len() as i64};
                    (directory,!directory,false,size)
                };
                if m.name=="size" {return Ok(Some(Long(size)));}
                let modified = meta.modified()?;
                if m.name == "getLastModifiedTime" {
                    return Ok(Some(self.date_value(TIME, millis(modified))?));
                }
                if self.text(arg(args,1)?)? != BASIC {
                    return Err(Fault::new("java/lang/UnsupportedOperationException","unsupported file attribute view"));
                }
                let attributes = self.new_object(BASIC)?;
                self.put(attributes,"size",Long(size))?;
                self.put(attributes,"isDirectory",directory.into())?;
                self.put(attributes,"isRegularFile",file.into())?;
                self.put(attributes,"isSymbolicLink",link.into())?;
                self.put(attributes,"isOther",(!directory && !file && !link).into())?;
                for (field, time) in [("lastModifiedTime",modified), ("creationTime",meta.created().unwrap_or(modified)), ("lastAccessTime",meta.accessed().unwrap_or(modified))] {
                    let value = self.date_value(TIME, millis(time))?;
                    self.put(attributes,field,value)?;
                }
                attributes
            }
            (BASIC,"fileKey") => Null,
            (BASIC,"size"|"isDirectory"|"isRegularFile"|"isSymbolicLink"|"isOther"|"lastModifiedTime"|"creationTime"|"lastAccessTime") => self.field(this,m.name),
            (TIME,"fromMillis") => self.date_value(TIME,first()?.long()?)?,
            (TIME,"from") if args.len()==1 => self.date_value(TIME,self.field(first()?,"millis").long()?)?,
            (TIME,"to") => crate::java::concurrent::convert(m, "MILLISECONDS", self.field(this,"millis").long()?, Some(self.text(first()?)?))?,
            (TIME,"toMillis") => self.field(this,"millis"),
            (TIME,"toInstant") => self.date_value("java/time/Instant",self.field(this,"millis").long()?)?,
            (TIME,"compareTo") => Value::Int(self.field(this,"millis").long()?.cmp(&self.field(first()?,"millis").long()?) as i32),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
