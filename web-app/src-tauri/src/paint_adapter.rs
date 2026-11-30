//! Opt-in, bounded local snapshot ownership. No host transport or general FS IPC.
use crate::persistence::{BoundProject, OpenTarget, Persistence};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub const MAX_BLOB: usize = 1_048_576;
const MAX_META: usize = 16_384;
const MAX_OPERATIONS: usize = 16;
const MAX_CANDIDATES: usize = 2;
pub const SOURCE_PIN: &str = match option_env!("PAINT_S1_SOURCE_PIN") {
    Some(value) => value,
    None => "unbuilt",
};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hex(value: &str, size: usize) -> bool {
    value.len() == size
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
        && value.as_bytes()[14] == b'4'
        && b"89ab".contains(&value.as_bytes()[19])
}
fn uuid() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let mut bytes = [0u8; 16];
        File::open("/dev/urandom")
            .map_err(err)?
            .read_exact(&mut bytes)
            .map_err(err)?;
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!(
            "{}-{}-{}-{}-{}",
            &h[..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..]
        ))
    }
    #[cfg(not(target_os = "macos"))]
    Err("S1_PLATFORM_NOT_IMPLEMENTED".into())
}

// All mutations use retained directory FDs. Path checks detect replacement;
// relative IO cannot follow a replacement into a different user directory.
struct Directory {
    file: File,
    path: PathBuf,
    #[cfg(unix)]
    identity: (u64, u64),
}
impl Directory {
    fn open(path: &Path) -> Result<Self, String> {
        let metadata = fs::symlink_metadata(path).map_err(err)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("S1_DIRECTORY_REQUIRED".into());
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC);
        }
        let file = options.open(path).map_err(err)?;
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            let m = file.metadata().map_err(err)?;
            if (m.dev(), m.ino()) != (metadata.dev(), metadata.ino()) {
                return Err("S1_ROOT_REPLACED".into());
            }
            (m.dev(), m.ino())
        };
        Ok(Self {
            file,
            path: path.to_path_buf(),
            #[cfg(unix)]
            identity,
        })
    }
    fn check(&self) -> Result<(), String> {
        let current = Self::open(&self.path)?;
        #[cfg(unix)]
        if current.identity != self.identity {
            return Err("S1_ROOT_REPLACED".into());
        }
        let _ = current;
        Ok(())
    }
    fn names(&self) -> Result<BTreeSet<String>, String> {
        self.check()?;
        // Enumerate the retained directory rather than reopening its path.
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fd = unsafe { libc::dup(self.file.as_raw_fd()) };
            if fd < 0 {
                return Err(err(std::io::Error::last_os_error()));
            }
            let dir = unsafe { libc::fdopendir(fd) };
            if dir.is_null() {
                unsafe {
                    libc::close(fd);
                }
                return Err(err(std::io::Error::last_os_error()));
            }
            unsafe {
                libc::rewinddir(dir);
            }
            let result = (|| {
                let mut names = BTreeSet::new();
                loop {
                    #[cfg(target_os = "macos")]
                    unsafe {
                        *libc::__error() = 0;
                    }
                    let entry = unsafe { libc::readdir(dir) };
                    if entry.is_null() {
                        #[cfg(target_os = "macos")]
                        if unsafe { *libc::__error() } != 0 {
                            return Err(err(std::io::Error::last_os_error()));
                        }
                        break;
                    }
                    let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) }
                        .to_str()
                        .map_err(err)?
                        .to_owned();
                    if name == "." || name == ".." {
                        continue;
                    }
                    if names.len() >= 64 {
                        return Err("S1_MEMBER_LIMIT".into());
                    }
                    names.insert(name);
                }
                Ok(names)
            })();
            unsafe {
                libc::closedir(dir);
            }
            self.check()?;
            result
        }
        #[cfg(not(unix))]
        Err("S1_PLATFORM_NOT_IMPLEMENTED".into())
    }
    fn child(&self, name: &str, create: bool) -> Result<Self, String> {
        self.check()?;
        if create {
            #[cfg(unix)]
            {
                use std::os::fd::AsRawFd;
                let c = std::ffi::CString::new(name).map_err(err)?;
                if unsafe { libc::mkdirat(self.file.as_raw_fd(), c.as_ptr(), 0o700) } != 0 {
                    return Err(err(std::io::Error::last_os_error()));
                }
            }
        }
        let child = Self::open(&self.path.join(name))?;
        self.check()?;
        Ok(child)
    }
    fn file(&self, name: &str, create: bool) -> Result<File, String> {
        self.check()?;
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
            return Err("S1_LEAF_REQUIRED".into());
        }
        #[cfg(unix)]
        {
            use std::os::fd::{AsRawFd, FromRawFd};
            let name = std::ffi::CString::new(name).map_err(err)?;
            let flags = if create {
                libc::O_RDWR | libc::O_CREAT | libc::O_EXCL
            } else {
                libc::O_RDONLY
            };
            let fd = unsafe {
                libc::openat(
                    self.file.as_raw_fd(),
                    name.as_ptr(),
                    flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
                    0o600,
                )
            };
            if fd < 0 {
                return Err(err(std::io::Error::last_os_error()));
            }
            let file = unsafe { File::from_raw_fd(fd) };
            let metadata = file.metadata().map_err(err)?;
            use std::os::unix::fs::MetadataExt;
            if !metadata.is_file() || metadata.nlink() != 1 {
                return Err("S1_REGULAR_UNIQUE_FILE_REQUIRED".into());
            }
            Ok(file)
        }
        #[cfg(not(unix))]
        Err("S1_PLATFORM_NOT_IMPLEMENTED".into())
    }
    fn read(&self, name: &str, max: usize) -> Result<Vec<u8>, String> {
        let file = self.file(name, false)?;
        let before = file.metadata().map_err(err)?;
        if before.len() > max as u64 {
            return Err("S1_LIMIT".into());
        }
        let mut bytes = Vec::new();
        file.take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        if bytes.len() as u64 != before.len() || bytes.len() > max {
            return Err("S1_CHANGED".into());
        }
        self.check()?;
        Ok(bytes)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let mut file = self.file(name, true)?;
        file.write_all(bytes).map_err(err)?;
        file.sync_all().map_err(err)
    }
    fn sync(&self) -> Result<(), String> {
        self.check()?;
        self.file.sync_all().map_err(err)
    }
    fn publish(&self, stage: &str, destination: &str) -> Result<(), String> {
        self.check()?;
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            let from = std::ffi::CString::new(stage).map_err(err)?;
            let to = std::ffi::CString::new(destination).map_err(err)?;
            if unsafe {
                libc::renameatx_np(
                    self.file.as_raw_fd(),
                    from.as_ptr(),
                    self.file.as_raw_fd(),
                    to.as_ptr(),
                    libc::RENAME_EXCL,
                )
            } != 0
            {
                return Err(err(std::io::Error::last_os_error()));
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        Err("S1_PLATFORM_NOT_IMPLEMENTED".into())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Identity {
    pub source_pin: String,
    pub profile_id: String,
    pub store_id: String,
    pub instance_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Marker {
    version: u32,
    source_pin: String,
    profile_id: String,
    store_id: String,
    document_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Owner {
    pub identity: Identity,
    pub key: String,
    pub generation: u64,
    pub revision: u64,
    pub saved_revision: u64,
    pub known: bool,
    pub dirty: bool,
    pub pending: bool,
    pub stroke: bool,
    pub busy: bool,
    pub recovery: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerProof {
    pub name: String,
    pub visible: bool,
    pub rgba_sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Content {
    pub width: u32,
    pub height: u32,
    pub active: u32,
    pub background: [u8; 4],
    pub layers: Vec<LayerProof>,
}
// The exact submitted business bytes are retained inside each strict manifest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Business {
    pub version: u32,
    pub operation_id: String,
    pub action: String,
    pub source_pin: String,
    pub profile_id: String,
    pub store_id: String,
    pub document_id: String,
    pub document_key: String,
    pub generation: u64,
    pub source_saved_revision: u64,
    pub blob_sha256: String,
    pub snapshot_id: Option<String>,
    pub snapshot_body_sha256: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    version: u32,
    pub body: String,
    pub body_sha256: String,
    pub blob_sha256: String,
    pub bytes: usize,
    pub content: Content,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    pub version: u32,
    pub operation_id: String,
    pub body_sha256: String,
    pub blob_sha256: String,
    pub bytes: usize,
    pub profile_id: String,
    pub store_id: String,
    pub document_id: String,
    pub source_pin: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub phase: &'static str,
    pub error: Option<String>,
    pub receipt: Receipt,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub token: String,
    pub blob_sha256: String,
    pub bytes: usize,
    pub document_id: String,
    pub manifest: Option<Manifest>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub identity: Identity,
    pub document_id: String,
    pub resource_profile: &'static str,
    pub pid: u32,
    pub owner: Option<Owner>,
    pub operation_unknown: bool,
    pub candidates: usize,
    pub operations: usize,
    pub operation_bodies: Vec<String>,
    pub host_registration: bool,
    pub accepted_close: bool,
}
enum Origin {
    Bound(BoundProject),
    Snapshot {
        directory: Directory,
        manifest: Option<Manifest>,
    },
    Import {
        directory: Directory,
        manifest: Manifest,
    },
}
struct Candidate {
    bytes: Vec<u8>,
    origin: Origin,
    owner: Owner,
    body: Option<String>,
}
struct Book {
    candidates: HashMap<String, Candidate>,
    verified: HashSet<String>,
}
pub struct Adapter {
    root: Directory,
    work: Directory,
    snapshots: Directory,
    operations: Directory,
    _lock: File,
    marker: Marker,
    pub identity: Identity,
    book: Mutex<Book>,
    mutation: Mutex<()>,
    #[cfg(test)]
    fault: Mutex<Option<&'static str>>,
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value).map_err(err)?;
    if bytes.len() > MAX_META {
        return Err("S1_METADATA_LIMIT".into());
    }
    Ok(bytes)
}
fn parse<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, String> {
    if bytes.len() > MAX_META {
        return Err("S1_METADATA_LIMIT".into());
    }
    serde_json::from_slice(bytes).map_err(err)
}
fn business(body: &str) -> Result<Business, String> {
    if body.len() > 2048 {
        return Err("S1_BUSINESS_LIMIT".into());
    }
    let value: Business = parse(body.as_bytes())?;
    if value.version != 1
        || !is_uuid(&value.operation_id)
        || !is_uuid(&value.profile_id)
        || !is_uuid(&value.store_id)
        || !is_uuid(&value.document_id)
        || !hex(&value.source_pin, 40)
        || !hex(&value.blob_sha256, 64)
        || value.document_key.is_empty()
        || value.document_key.len() > 64
        || !value
            .document_key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        || value.generation == 0
        || value.generation > 9_007_199_254_740_991
        || value.source_saved_revision == 0
        || value.source_saved_revision > 9_007_199_254_740_991
        || !["export", "import"].contains(&value.action.as_str())
        || value.snapshot_id.as_ref().is_some_and(|id| !is_uuid(id))
        || (value.action == "import") != value.snapshot_id.is_some()
        || (value.action == "import") != value.snapshot_body_sha256.is_some()
        || value
            .snapshot_body_sha256
            .as_ref()
            .is_some_and(|hash| !hex(hash, 64))
    {
        return Err("S1_BUSINESS_INVALID".into());
    }
    Ok(value)
}

// Native preflight independently bounds the wire records; the existing TS
// decoder then verifies the complete PNG pixels and returns the content proof.
fn shape(bytes: &[u8], proof: &Content) -> Result<(), String> {
    if bytes.len() < 28 || bytes.len() > MAX_BLOB || &bytes[..8] != b"RPAINT01" {
        return Err("S1_PROJECT_LIMIT".into());
    }
    let u32at = |offset: usize| -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            bytes
                .get(offset..offset + 4)
                .ok_or("S1_TRUNCATED")?
                .try_into()
                .map_err(err)?,
        ))
    };
    let (width, height, layers, active, bg) =
        (u32at(8)?, u32at(12)?, u32at(16)?, u32at(20)?, u32at(24)?);
    if width == 0
        || height == 0
        || width > 64
        || height > 64
        || !(1..=2).contains(&layers)
        || width as u64 * height as u64 * layers as u64 > 8192
        || active >= layers
        || (width, height, active) != (proof.width, proof.height, proof.active)
        || proof.layers.len() != layers as usize
        || proof.background
            != [
                (bg >> 16) as u8,
                (bg >> 8) as u8,
                bg as u8,
                (bg >> 24) as u8,
            ]
    {
        return Err("S1_CONTENT_LIMIT_OR_MISMATCH".into());
    }
    let mut offset = 28;
    for layer in &proof.layers {
        let length = u32at(offset)? as usize;
        offset += 4;
        if length > 1024 || !hex(&layer.rgba_sha256, 64) {
            return Err("S1_LAYER_INVALID".into());
        }
        let name = std::str::from_utf8(bytes.get(offset..offset + length).ok_or("S1_TRUNCATED")?)
            .map_err(err)?;
        offset += length;
        let visible = *bytes.get(offset).ok_or("S1_TRUNCATED")?;
        offset += 1;
        let png_length = u32at(offset)? as usize;
        offset += 4;
        let png = bytes
            .get(offset..offset + png_length)
            .ok_or("S1_TRUNCATED")?;
        if name != layer.name
            || name.encode_utf16().count() > 256
            || visible > 1
            || (visible == 1) != layer.visible
            || png.len() < 33
            || png[..8] != [137, 80, 78, 71, 13, 10, 26, 10]
            || png[16..20] != width.to_be_bytes()
            || png[20..24] != height.to_be_bytes()
        {
            return Err("S1_READER_PROOF_MISMATCH".into());
        }
        offset += png_length;
    }
    if offset != bytes.len() {
        return Err("S1_TRAILING".into());
    }
    Ok(())
}

impl Adapter {
    pub fn open(root: &Path, source_pin: &str) -> Result<Arc<Self>, String> {
        if !cfg!(target_os = "macos") {
            return Err("S1_PLATFORM_NOT_IMPLEMENTED".into());
        }
        if !hex(source_pin, 40) {
            return Err("S1_EXACT_SOURCE_BUILD_REQUIRED".into());
        }
        let parent = fs::canonicalize(root.parent().ok_or("S1_PARENT_REQUIRED")?).map_err(err)?;
        let leaf = root.file_name().ok_or("S1_ROOT_REQUIRED")?;
        let path = parent.join(leaf);
        let root = match fs::symlink_metadata(&path) {
            Ok(_) => Directory::open(&path)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let parent = Directory::open(&parent)?;
                let name = leaf.to_str().ok_or("S1_UTF8_ROOT_REQUIRED")?;
                parent.child(name, true)?
            }
            Err(e) => return Err(err(e)),
        };
        let names = root.names()?;
        let fresh = names.is_empty();
        if !fresh && !names.contains("paint-profile.json") {
            return Err("S1_NONEMPTY_UNOWNED_ROOT".into());
        }
        let marker: Marker = if fresh {
            Marker {
                version: 1,
                source_pin: source_pin.to_owned(),
                profile_id: uuid()?,
                store_id: uuid()?,
                document_id: uuid()?,
            }
        } else {
            let marker: Marker = parse(&root.read("paint-profile.json", MAX_META)?)?;
            if marker.version != 1
                || marker.source_pin != source_pin
                || !is_uuid(&marker.profile_id)
                || !is_uuid(&marker.store_id)
                || !is_uuid(&marker.document_id)
                || names
                    != [
                        "paint-profile.json",
                        "adapter.lock",
                        "app",
                        "work",
                        "snapshots",
                        "operations",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            {
                return Err("S1_PROFILE_UNKNOWN_OR_FUTURE".into());
            }
            marker
        };
        let lock = root.file("adapter.lock", fresh)?;
        fs2::FileExt::try_lock_exclusive(&lock).map_err(|_| "S1_PROFILE_LOCKED")?;
        if fresh {
            root.write("paint-profile.json", &json(&marker)?)?;
        }
        let app = root.child("app", fresh)?;
        let work = root.child("work", fresh)?;
        let snapshots = root.child("snapshots", fresh)?;
        let operations = root.child("operations", fresh)?;
        if !fresh {
            if !work.names()?.iter().all(|name| name == "drawing.rpaint") {
                return Err("S1_UNKNOWN_WORK_MEMBER".into());
            }
            if !app
                .names()?
                .iter()
                .all(|name| ["session.lock", "recovery"].contains(&name.as_str()))
            {
                return Err("S1_UNKNOWN_APP_MEMBER".into());
            }
        }
        app.sync()?;
        work.sync()?;
        snapshots.sync()?;
        operations.sync()?;
        root.sync()?;
        let identity = Identity {
            source_pin: source_pin.to_owned(),
            profile_id: marker.profile_id.clone(),
            store_id: marker.store_id.clone(),
            instance_id: uuid()?,
        };
        let adapter = Arc::new(Self {
            root,
            work,
            snapshots,
            operations,
            _lock: lock,
            marker,
            identity,
            book: Mutex::new(Book {
                candidates: HashMap::new(),
                verified: HashSet::new(),
            }),
            mutation: Mutex::new(()),
            #[cfg(test)]
            fault: Mutex::new(None),
        });
        adapter.audit()?;
        Ok(adapter)
    }
    pub fn app_root(&self) -> PathBuf {
        self.root.path.join("app")
    }
    pub fn legacy_root(&self) -> PathBuf {
        self.root.path.join("legacy-unused")
    }
    pub fn editable_path(&self) -> PathBuf {
        self.work.path.join("drawing.rpaint")
    }
    fn audit(&self) -> Result<BTreeSet<String>, String> {
        self.root.check()?;
        let current: Marker = parse(&self.root.read("paint-profile.json", MAX_META)?)?;
        if current != self.marker {
            return Err("S1_PROFILE_CHANGED".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let retained = self._lock.metadata().map_err(err)?;
            let current = self
                .root
                .file("adapter.lock", false)?
                .metadata()
                .map_err(err)?;
            if (retained.dev(), retained.ino()) != (current.dev(), current.ino()) {
                return Err("S1_LOCK_REPLACED".into());
            }
        }
        if self.root.names()?
            != [
                "paint-profile.json",
                "adapter.lock",
                "app",
                "work",
                "snapshots",
                "operations",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        {
            return Err("S1_UNKNOWN_ROOT_MEMBER".into());
        }
        if !self
            .work
            .names()?
            .iter()
            .all(|name| name == "drawing.rpaint")
        {
            return Err("S1_UNKNOWN_WORK_MEMBER".into());
        }
        let mut ids = BTreeSet::new();
        for (directory, stages) in [(&self.snapshots, true), (&self.operations, false)] {
            for name in directory.names()? {
                let id = if stages {
                    name.strip_prefix(".stage-").unwrap_or(&name)
                } else {
                    &name
                };
                if !is_uuid(id) || !ids.insert(id.to_owned()) {
                    return Err("S1_UNKNOWN_OR_DUPLICATE_OPERATION".into());
                }
                let child = directory.child(&name, false)?;
                let allowed: &[&str] = if stages {
                    &["document.rpaint", "manifest.json", "receipt.json"]
                } else {
                    &["document.rpaint", "intent.json", "receipt.json"]
                };
                if !child
                    .names()?
                    .iter()
                    .all(|name| allowed.contains(&name.as_str()))
                {
                    return Err("S1_UNKNOWN_OPERATION_MEMBER".into());
                }
            }
        }
        if ids.len() > MAX_OPERATIONS {
            return Err("S1_OPERATION_LIMIT".into());
        }
        Ok(ids)
    }
    fn owner(&self, owner: &Owner, clean: bool) -> Result<(), String> {
        self.audit()?;
        if owner.identity != self.identity
            || !owner.known
            || owner.generation == 0
            || owner.revision == 0
            || owner.generation > 9_007_199_254_740_991
            || owner.revision > 9_007_199_254_740_991
            || owner.saved_revision > 9_007_199_254_740_991
            || owner.key.is_empty()
            || owner.key.len() > 64
            || !owner
                .key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            || owner.pending
            || owner.stroke
            || owner.busy
            || owner.recovery
            || clean && (owner.dirty || owner.revision != owner.saved_revision)
        {
            return Err("S1_OWNER_NOT_CURRENT_CLEAN".into());
        }
        Ok(())
    }
    fn validate_body(&self, body: &str, action: &str) -> Result<Business, String> {
        let value = business(body)?;
        if value.action != action
            || value.source_pin != self.marker.source_pin
            || value.profile_id != self.marker.profile_id
            || value.store_id != self.marker.store_id
            || value.document_id != self.marker.document_id
        {
            return Err("S1_WRONG_BODY_IDENTITY".into());
        }
        Ok(value)
    }
    fn admit(&self, body: &str, action: &str) -> Result<Business, String> {
        let value = self.validate_body(body, action)?;
        let ids = self.audit()?;
        if !ids.contains(&value.operation_id) && ids.len() >= MAX_OPERATIONS {
            return Err("S1_OPERATION_LIMIT".into());
        }
        Ok(value)
    }
    pub fn status(&self, owner: Option<Owner>) -> Result<Status, String> {
        let ids = self.audit()?;
        if let Some(owner) = &owner
            && owner.identity != self.identity
        {
            return Err("S1_WRONG_INSTANCE".into());
        }
        let book = self.book.lock().map_err(err)?;
        let mut operation_bodies = Vec::new();
        for id in &ids {
            let (parent, name, file) = if self.operations.names()?.contains(id) {
                (&self.operations, id.clone(), "intent.json")
            } else if self.snapshots.names()?.contains(id) {
                (&self.snapshots, id.clone(), "manifest.json")
            } else {
                (&self.snapshots, format!(".stage-{id}"), "manifest.json")
            };
            let directory = parent.child(&name, false)?;
            if let Ok(bytes) = directory.read(file, MAX_META)
                && let Ok(manifest) = parse::<Manifest>(&bytes)
                && business(&manifest.body).is_ok_and(|body| body.operation_id == *id)
            {
                operation_bodies.push(manifest.body);
            }
        }
        Ok(Status {
            identity: self.identity.clone(),
            document_id: self.marker.document_id.clone(),
            resource_profile: "desktop",
            pid: std::process::id(),
            owner,
            operation_unknown: ids.iter().any(|id| !book.verified.contains(id)),
            candidates: book.candidates.len(),
            operations: ids.len(),
            operation_bodies,
            host_registration: false,
            accepted_close: false,
        })
    }
    fn put_candidate(&self, candidate: Candidate) -> Result<Prepared, String> {
        let mut book = self.book.lock().map_err(err)?;
        if book.candidates.len() >= MAX_CANDIDATES {
            return Err("S1_CANDIDATE_LIMIT".into());
        }
        let prepared = Prepared {
            token: uuid()?,
            blob_sha256: digest(&candidate.bytes),
            bytes: candidate.bytes.len(),
            document_id: self.marker.document_id.clone(),
            manifest: match &candidate.origin {
                Origin::Snapshot { manifest, .. } => manifest.clone(),
                Origin::Import { manifest, .. } => Some(manifest.clone()),
                Origin::Bound(_) => None,
            },
        };
        book.candidates.insert(prepared.token.clone(), candidate);
        Ok(prepared)
    }
    pub fn candidate_bytes(&self, identity: &Identity, token: &str) -> Result<Vec<u8>, String> {
        if identity != &self.identity {
            return Err("S1_WRONG_INSTANCE".into());
        }
        self.audit()?;
        let book = self.book.lock().map_err(err)?;
        let candidate = book.candidates.get(token).ok_or("S1_TOKEN_EXPIRED")?;
        match &candidate.origin {
            Origin::Snapshot { directory, .. } | Origin::Import { directory, .. } => {
                directory.check()?
            }
            Origin::Bound(_) => {}
        }
        Ok(candidate.bytes.clone())
    }
    pub fn cancel(&self, identity: &Identity, token: &str) -> Result<(), String> {
        let _mutation = self.mutation.lock().map_err(err)?;
        if identity != &self.identity {
            return Err("S1_WRONG_INSTANCE".into());
        }
        self.book.lock().map_err(err)?.candidates.remove(token);
        Ok(())
    }
    pub fn prepare_export(
        &self,
        store: &Arc<Persistence>,
        owner: Owner,
        body: Option<String>,
    ) -> Result<Prepared, String> {
        if let Some(body) = &body {
            let value = self.validate_body(body, "export")?;
            for name in [
                value.operation_id.clone(),
                format!(".stage-{}", value.operation_id),
            ] {
                if self.snapshots.names()?.contains(&name) {
                    let dir = self.snapshots.child(&name, false)?;
                    let (manifest, bytes, _) = self.bundle(&dir)?;
                    if manifest.body != *body {
                        return Err("S1_OPERATION_BODY_MISMATCH".into());
                    }
                    if owner.identity != self.identity {
                        return Err("S1_WRONG_INSTANCE".into());
                    }
                    return self.put_candidate(Candidate {
                        bytes,
                        origin: Origin::Snapshot {
                            directory: dir,
                            manifest: Some(manifest),
                        },
                        owner,
                        body: Some(body.clone()),
                    });
                }
            }
        }
        if self.audit()?.len() >= MAX_OPERATIONS {
            return Err("S1_OPERATION_LIMIT".into());
        }
        if self.book.lock().map_err(err)?.candidates.len() >= MAX_CANDIDATES {
            return Err("S1_CANDIDATE_LIMIT".into());
        }
        self.owner(&owner, true)?;
        let bound = store.capture_bound(owner.generation, &owner.key, MAX_BLOB as u64)?;
        store.bound_at(&bound, &self.editable_path())?;
        store
            .sync_bound(&bound)
            .map_err(|e| format!("S1_CANONICAL_DURABILITY_UNKNOWN: {e}"))?;
        self.put_candidate(Candidate {
            bytes: bound.bytes.clone(),
            origin: Origin::Bound(bound),
            owner,
            body,
        })
    }
    fn bundle(&self, dir: &Directory) -> Result<(Manifest, Vec<u8>, Receipt), String> {
        if dir.names()?
            != ["document.rpaint", "manifest.json", "receipt.json"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        {
            return Err("S1_PARTIAL_OR_UNKNOWN_BUNDLE".into());
        }
        let manifest: Manifest = parse(&dir.read("manifest.json", MAX_META)?)?;
        let receipt: Receipt = parse(&dir.read("receipt.json", MAX_META)?)?;
        let value = business(&manifest.body)?;
        let bytes = dir.read("document.rpaint", MAX_BLOB)?;
        if manifest.version != 1
            || manifest.body_sha256 != digest(manifest.body.as_bytes())
            || manifest.bytes != bytes.len()
            || manifest.blob_sha256 != digest(&bytes)
            || value.blob_sha256 != manifest.blob_sha256
            || receipt != Self::receipt(&value, &manifest)
            || value.source_pin != self.marker.source_pin
            || value.action != "export"
        {
            return Err("S1_BUNDLE_MISMATCH".into());
        }
        shape(&bytes, &manifest.content)?;
        Ok((manifest, bytes, receipt))
    }
    fn receipt(body: &Business, manifest: &Manifest) -> Receipt {
        Receipt {
            version: 1,
            operation_id: body.operation_id.clone(),
            body_sha256: manifest.body_sha256.clone(),
            blob_sha256: manifest.blob_sha256.clone(),
            bytes: manifest.bytes,
            profile_id: body.profile_id.clone(),
            store_id: body.store_id.clone(),
            document_id: body.document_id.clone(),
            source_pin: body.source_pin.clone(),
        }
    }
    pub fn publish(
        &self,
        store: &Arc<Persistence>,
        owner: Owner,
        token: &str,
        body: &str,
        content: Content,
    ) -> Result<Outcome, String> {
        let _mutation = self.mutation.lock().map_err(err)?;
        let value = self.admit(body, "export")?;
        // Keep candidate admission/publish synchronous inside this owner. No
        // concurrent publish can pass the same absence check and overwrite data.
        let mut book = self.book.lock().map_err(err)?;
        let candidate = book.candidates.get_mut(token).ok_or("S1_TOKEN_EXPIRED")?;
        if owner.identity != self.identity
            || candidate.owner.identity != owner.identity
            || candidate
                .body
                .as_ref()
                .is_some_and(|original| original != body)
            || digest(&candidate.bytes) != value.blob_sha256
        {
            return Err("S1_CANDIDATE_BODY_MISMATCH".into());
        }
        candidate.body = Some(body.to_owned());
        shape(&candidate.bytes, &content)?;
        let manifest = Manifest {
            version: 1,
            body: body.to_owned(),
            body_sha256: digest(body.as_bytes()),
            blob_sha256: value.blob_sha256.clone(),
            bytes: candidate.bytes.len(),
            content,
        };
        let receipt = Self::receipt(&value, &manifest);
        let stage_name = format!(".stage-{}", value.operation_id);
        let existing = self.snapshots.names()?;
        if existing.contains(&value.operation_id) || existing.contains(&stage_name) {
            let name = if existing.contains(&value.operation_id) {
                &value.operation_id
            } else {
                &stage_name
            };
            let directory = self.snapshots.child(name, false)?;
            let (previous, bytes, original_receipt) = self.bundle(&directory)?;
            if previous != manifest || bytes != candidate.bytes {
                return Err("S1_OPERATION_BODY_MISMATCH".into());
            }
            for file in ["document.rpaint", "manifest.json", "receipt.json"] {
                directory.file(file, false)?.sync_all().map_err(err)?;
            }
            directory.sync()?;
            if name == &stage_name {
                self.snapshots.publish(&stage_name, &value.operation_id)?;
            }
            let (phase, error) = match self.parent_sync(&self.snapshots) {
                Ok(()) => {
                    book.verified.insert(value.operation_id);
                    ("accepted", None)
                }
                Err(cause) => {
                    book.verified.remove(&value.operation_id);
                    (
                        "published_unknown",
                        Some(cause.chars().take(1024).collect()),
                    )
                }
            };
            book.candidates.remove(token);
            return Ok(Outcome {
                phase,
                error,
                receipt: original_receipt,
            });
        }
        self.owner(&owner, true)?;
        if candidate.owner != owner {
            return Err("S1_OWNER_CHANGED".into());
        }
        if value.document_key != owner.key
            || value.generation != owner.generation
            || value.source_saved_revision != owner.saved_revision
        {
            return Err("S1_BUSINESS_DOCUMENT_MISMATCH".into());
        }
        let Origin::Bound(bound) = &candidate.origin else {
            return Err("S1_BOUND_CANDIDATE_REQUIRED".into());
        };
        store.check_bound(bound)?;
        let directory = self.snapshots.child(&stage_name, true)?;
        self.snapshots.sync()?;
        directory.write("manifest.json", &json(&manifest)?)?;
        directory.sync()?;
        self.inject("before_blob")?;
        directory.write("document.rpaint", &candidate.bytes)?;
        directory.write("receipt.json", &json(&receipt)?)?;
        self.bundle(&directory)?;
        directory.sync()?;
        store.check_bound(bound)?;
        self.root.check()?;
        self.snapshots.publish(&stage_name, &value.operation_id)?;
        let (phase, error) = match self.parent_sync(&self.snapshots) {
            Ok(()) => {
                book.verified.insert(value.operation_id);
                ("accepted", None)
            }
            Err(cause) => {
                book.verified.remove(&value.operation_id);
                (
                    "published_unknown",
                    Some(cause.chars().take(1024).collect()),
                )
            }
        };
        book.candidates.remove(token);
        Ok(Outcome {
            phase,
            error,
            receipt,
        })
    }
    fn inject(&self, _point: &str) -> Result<(), String> {
        #[cfg(test)]
        {
            let fault = *self.fault.lock().map_err(err)?;
            if fault == Some(_point) {
                return Err(format!("S1_INJECTED_{_point}"));
            }
            if _point == "before_blob" && fault == Some("enospc") {
                return Err(format!(
                    "S1_INJECTED_ENOSPC: {}",
                    std::io::Error::from_raw_os_error(28)
                ));
            }
        }
        Ok(())
    }
    fn parent_sync(&self, dir: &Directory) -> Result<(), String> {
        self.inject("parent_sync_eio")?;
        dir.sync()
    }
    pub fn select_import(&self, owner: Owner, path: &Path) -> Result<Prepared, String> {
        if self.audit()?.len() >= MAX_OPERATIONS {
            return Err("S1_OPERATION_LIMIT".into());
        }
        self.owner(&owner, true)?;
        if !self.work.names()?.is_empty() {
            return Err("S1_EMPTY_RECEIVER_REQUIRED".into());
        }
        let dir = Directory::open(path)?;
        if dir.path.starts_with(&self.root.path) {
            return Err("S1_DISTINCT_RECEIVER_REQUIRED".into());
        }
        let (manifest, bytes, _) = self.bundle(&dir)?;
        let source = business(&manifest.body)?;
        if source.profile_id == self.marker.profile_id
            || path.file_name().and_then(|v| v.to_str()) != Some(&source.operation_id)
        {
            return Err("S1_SNAPSHOT_IDENTITY_MISMATCH".into());
        }
        self.put_candidate(Candidate {
            bytes,
            origin: Origin::Import {
                directory: dir,
                manifest,
            },
            owner,
            body: None,
        })
    }
    pub fn prepare_import_resume(&self, owner: Owner, body: &str) -> Result<Prepared, String> {
        if owner.identity != self.identity {
            return Err("S1_WRONG_INSTANCE".into());
        }
        let value = self.validate_body(body, "import")?;
        let dir = self.operations.child(&value.operation_id, false)?;
        let intent: Manifest = parse(&dir.read("intent.json", MAX_META)?)?;
        let bytes = dir.read("document.rpaint", MAX_BLOB)?;
        if intent.body != body
            || intent.blob_sha256 != digest(&bytes)
            || intent.bytes != bytes.len()
            || intent.body_sha256 != digest(body.as_bytes())
        {
            return Err("S1_IMPORT_INTENT_MISMATCH".into());
        }
        shape(&bytes, &intent.content)?;
        self.put_candidate(Candidate {
            bytes,
            origin: Origin::Import {
                directory: dir,
                manifest: intent,
            },
            owner,
            body: Some(body.to_owned()),
        })
    }
    pub fn import_write(
        &self,
        store: &Arc<Persistence>,
        owner: Owner,
        token: &str,
        body: &str,
        content: Content,
    ) -> Result<OpenTarget, String> {
        let _mutation = self.mutation.lock().map_err(err)?;
        self.owner(&owner, true)?;
        let value = self.admit(body, "import")?;
        // Move the bounded candidate out across native async write; another
        // operation cannot substitute bytes or reuse its token during the await.
        let mut candidate = {
            let mut book = self.book.lock().map_err(err)?;
            let candidate = book.candidates.get_mut(token).ok_or("S1_TOKEN_EXPIRED")?;
            if candidate.owner != owner
                || candidate.body.as_ref().is_some_and(|b| b != body)
                || value.blob_sha256 != digest(&candidate.bytes)
            {
                return Err("S1_CANDIDATE_BODY_MISMATCH".into());
            }
            if candidate.body.is_none()
                && (value.document_key != owner.key
                    || value.generation != owner.generation
                    || value.source_saved_revision != owner.saved_revision)
            {
                return Err("S1_BUSINESS_DOCUMENT_MISMATCH".into());
            }
            let Origin::Import {
                directory,
                manifest,
            } = &candidate.origin
            else {
                return Err("S1_IMPORT_CANDIDATE_REQUIRED".into());
            };
            directory.check()?;
            if content != manifest.content {
                return Err("S1_READER_PROOF_MISMATCH".into());
            }
            let source = business(&manifest.body)?;
            if source.action == "export"
                && (value.snapshot_id.as_deref() != Some(&source.operation_id)
                    || value.snapshot_body_sha256.as_deref() != Some(&manifest.body_sha256))
                || source.action == "import" && manifest.body != body
            {
                return Err("S1_SNAPSHOT_IDENTITY_MISMATCH".into());
            }
            shape(&candidate.bytes, &content)?;
            candidate.body = Some(body.to_owned());
            Candidate {
                bytes: candidate.bytes.clone(),
                origin: Origin::Import {
                    directory: Directory::open(&directory.path)?,
                    manifest: manifest.clone(),
                },
                owner: candidate.owner.clone(),
                body: Some(body.to_owned()),
            }
        };
        let intent = Manifest {
            version: 1,
            body: body.to_owned(),
            body_sha256: digest(body.as_bytes()),
            blob_sha256: value.blob_sha256.clone(),
            bytes: candidate.bytes.len(),
            content,
        };
        let existing = self.operations.names()?;
        let dir = if existing.contains(&value.operation_id) {
            let dir = self.operations.child(&value.operation_id, false)?;
            let previous: Manifest = parse(&dir.read("intent.json", MAX_META)?)?;
            if previous != intent || dir.read("document.rpaint", MAX_BLOB)? != candidate.bytes {
                return Err("S1_OPERATION_BODY_MISMATCH".into());
            }
            dir
        } else {
            if !self.work.names()?.is_empty() {
                return Err("S1_EMPTY_RECEIVER_REQUIRED".into());
            }
            let dir = self.operations.child(&value.operation_id, true)?;
            self.operations.sync()?;
            dir.write("intent.json", &json(&intent)?)?;
            dir.write("document.rpaint", &candidate.bytes)?;
            dir.sync()?;
            self.operations.sync()?;
            dir
        };
        let names = dir.names()?;
        if !names
            .iter()
            .all(|name| ["document.rpaint", "intent.json", "receipt.json"].contains(&name.as_str()))
        {
            return Err("S1_UNKNOWN_IMPORT_MEMBER".into());
        }
        if self.work.names()?.contains("drawing.rpaint") {
            if self.work.read("drawing.rpaint", MAX_BLOB)? != candidate.bytes {
                return Err("S1_TARGET_MISMATCH_PRESERVED".into());
            }
        } else {
            let target = store.register_save(&self.editable_path(), owner.generation, true)?;
            let mut job = store.claim_save(&target.token, candidate.bytes.len(), true)?;
            tokio::runtime::Builder::new_current_thread()
                .build()
                .map_err(err)?
                .block_on(job.write(&candidate.bytes))?;
            job.commit()?.ok_or("S1_SAVE_RECEIPT_REQUIRED")?;
        }
        self.inject("after_import_write")?;
        self.root.check()?;
        let open = store.register_open(&self.editable_path())?;
        let bytes = store.read_selected(&open.token)?;
        if bytes != candidate.bytes {
            return Err("S1_TARGET_MISMATCH_PRESERVED".into());
        }
        self.work
            .file("drawing.rpaint", false)?
            .sync_all()
            .map_err(|e| format!("S1_CANONICAL_DURABILITY_UNKNOWN: {e}"))?;
        self.parent_sync(&self.work)
            .map_err(|e| format!("S1_CANONICAL_DURABILITY_UNKNOWN: {e}"))?;
        candidate.body = Some(body.to_owned());
        candidate.origin = Origin::Import {
            directory: dir,
            manifest: intent,
        };
        self.book
            .lock()
            .map_err(err)?
            .candidates
            .insert(token.to_owned(), candidate);
        Ok(open)
    }
    pub fn finish_import(
        &self,
        store: &Arc<Persistence>,
        owner: Owner,
        token: &str,
        body: &str,
        content: Content,
    ) -> Result<Outcome, String> {
        let _mutation = self.mutation.lock().map_err(err)?;
        self.owner(&owner, true)?;
        let value = self.validate_body(body, "import")?;
        let mut book = self.book.lock().map_err(err)?;
        let candidate = book.candidates.get(token).ok_or("S1_TOKEN_EXPIRED")?;
        let Origin::Import {
            directory,
            manifest,
        } = &candidate.origin
        else {
            return Err("S1_IMPORT_CANDIDATE_REQUIRED".into());
        };
        if candidate.body.as_deref() != Some(body)
            || owner.identity != candidate.owner.identity
            || manifest.content != content
        {
            return Err("S1_IMPORT_PROOF_MISMATCH".into());
        }
        let captured = store.capture_bound(owner.generation, &owner.key, MAX_BLOB as u64)?;
        store.bound_at(&captured, &self.editable_path())?;
        if captured.bytes != candidate.bytes {
            return Err("S1_BOUND_TARGET_MISMATCH".into());
        }
        store
            .sync_bound(&captured)
            .map_err(|e| format!("S1_CANONICAL_DURABILITY_UNKNOWN: {e}"))?;
        let receipt = Self::receipt(&value, manifest);
        if directory.names()?.contains("receipt.json") {
            let original: Receipt = parse(&directory.read("receipt.json", MAX_META)?)?;
            if original != receipt {
                return Err("S1_OPERATION_BODY_MISMATCH".into());
            }
            directory
                .file("receipt.json", false)?
                .sync_all()
                .map_err(err)?;
        } else {
            directory.write("receipt.json", &json(&receipt)?)?;
        }
        directory.sync()?;
        let (phase, error) = match self.parent_sync(&self.operations) {
            Ok(()) => {
                book.verified.insert(value.operation_id);
                ("accepted", None)
            }
            Err(cause) => {
                book.verified.remove(&value.operation_id);
                (
                    "published_unknown",
                    Some(cause.chars().take(1024).collect()),
                )
            }
        };
        book.candidates.remove(token);
        Ok(Outcome {
            phase,
            error,
            receipt,
        })
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use base64::Engine;
    use std::process::Command;

    // Produced by the existing TS encodeProject. Exact pixels are independently
    // asserted by the TS decoder test and by the post-test filesystem reader.
    fn fixture() -> (Vec<u8>, Content) {
        let bytes = base64::engine::general_purpose::STANDARD.decode("UlBBSU5UMDEDAAAAAgAAAAIAAAAAAAAAAAAAAA0AAADtlanshLEg7JuQ67O4AVEAAACJUE5HDQoaCgAAAA1JSERSAAAAAwAAAAIIBgAAAJ10ZhoAAAAYSURBVHheYxBU9GU4KcbdwMnB/p8BGQAAN0ADAVJu8aUAAAAASUVORK5CYIIQAAAA7Iio7J2AIOugiOydtOyWtABDAAAAiVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAACklEQVR4XmPACQAAGgABrA//0QAAAABJRU5ErkJggg==").unwrap();
        assert_eq!(
            digest(&bytes),
            "2ccdc58eb8db7e787c3f327fde1efcf2bbc106d00350dba4562efe87d3f734b4"
        );
        let proof = Content {
            width: 3,
            height: 2,
            active: 0,
            background: [0; 4],
            layers: vec![
                LayerProof {
                    name: "합성 원본".into(),
                    visible: true,
                    rgba_sha256: "87d1741faabe43bb2a02522d5ccb11c8afaf10f842b01ef4ca926dac39c1b8f8"
                        .into(),
                },
                LayerProof {
                    name: "숨은 레이어".into(),
                    visible: false,
                    rgba_sha256: "9d908ecfb6b256def8b49a7c504e6c889c4b0e41fe6ce3e01863dd7b61a20aa0"
                        .into(),
                },
            ],
        };
        (bytes, proof)
    }
    fn pin() -> String {
        if hex(SOURCE_PIN, 40) {
            SOURCE_PIN.into()
        } else {
            "1".repeat(40)
        }
    }
    fn case() -> PathBuf {
        let parent = std::env::var_os("PAINT_S1_TEST_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = parent.join(format!("paint-s1-{}", uuid().unwrap()));
        fs::create_dir(&root).unwrap();
        println!("S1_PRESERVED_CASE {}", root.display());
        root
    }
    fn setup(path: &Path) -> (Arc<Adapter>, Arc<Persistence>, Owner) {
        let adapter = Adapter::open(path, &pin()).unwrap();
        let store = Persistence::new(&adapter.app_root(), &adapter.legacy_root()).unwrap();
        store.activate(1, "doc-a".into(), None, false).unwrap();
        let owner = Owner {
            identity: adapter.identity.clone(),
            key: "doc-a".into(),
            generation: 1,
            revision: 1,
            saved_revision: 1,
            known: true,
            dirty: false,
            pending: false,
            stroke: false,
            busy: false,
            recovery: false,
        };
        (adapter, store, owner)
    }
    fn save(adapter: &Adapter, store: &Arc<Persistence>, bytes: &[u8]) {
        let target = store
            .register_save(&adapter.editable_path(), 1, true)
            .unwrap();
        let mut job = store.claim_save(&target.token, bytes.len(), true).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(job.write(bytes))
            .unwrap();
        job.commit().unwrap();
    }
    fn body(adapter: &Adapter, action: &str, bytes: &[u8], source: Option<&Manifest>) -> String {
        String::from_utf8(
            json(&Business {
                version: 1,
                operation_id: uuid().unwrap(),
                action: action.into(),
                source_pin: pin(),
                profile_id: adapter.marker.profile_id.clone(),
                store_id: adapter.marker.store_id.clone(),
                document_id: adapter.marker.document_id.clone(),
                document_key: "doc-a".into(),
                generation: 1,
                source_saved_revision: 1,
                blob_sha256: digest(bytes),
                snapshot_id: source.map(|m| business(&m.body).unwrap().operation_id),
                snapshot_body_sha256: source.map(|m| m.body_sha256.clone()),
            })
            .unwrap(),
        )
        .unwrap()
    }
    fn exported(root: &Path) -> (Arc<Adapter>, Arc<Persistence>, Owner, String, PathBuf) {
        let (adapter, store, owner) = setup(root);
        let (bytes, content) = fixture();
        save(&adapter, &store, &bytes);
        let prepared = adapter.prepare_export(&store, owner.clone(), None).unwrap();
        let body = body(&adapter, "export", &bytes, None);
        let outcome = adapter
            .publish(&store, owner.clone(), &prepared.token, &body, content)
            .unwrap();
        assert_eq!(outcome.phase, "accepted");
        let bundle = adapter
            .snapshots
            .path
            .join(business(&body).unwrap().operation_id);
        (adapter, store, owner, body, bundle)
    }

    #[test]
    fn bootstrap_guards_and_retained_locks() {
        let root = case();
        let foreign = root.join("foreign");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("keep"), b"original").unwrap();
        assert!(Adapter::open(&foreign, &pin()).is_err());
        assert_eq!(fs::read(foreign.join("keep")).unwrap(), b"original");
        let profile = root.join("profile");
        let adapter = Adapter::open(&profile, &pin()).unwrap();
        assert!(Adapter::open(&profile, &pin()).is_err());
        assert!(Adapter::open(&profile, &"2".repeat(40)).is_err());
        let id = adapter.identity.profile_id.clone();
        drop(adapter);
        let reopened = Adapter::open(&profile, &pin()).unwrap();
        assert_eq!(reopened.identity.profile_id, id);
        drop(reopened);
        let original = fs::read(profile.join("paint-profile.json")).unwrap();
        fs::write(root.join("original-marker.json"), &original).unwrap();
        let mut future: serde_json::Value = serde_json::from_slice(&original).unwrap();
        future["version"] = 2.into();
        let future = serde_json::to_vec(&future).unwrap();
        fs::write(profile.join("paint-profile.json"), &future).unwrap();
        assert!(Adapter::open(&profile, &pin()).is_err());
        assert_eq!(
            fs::read(profile.join("paint-profile.json")).unwrap(),
            future
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&foreign, root.join("link")).unwrap();
            assert!(Adapter::open(&root.join("link"), &pin()).is_err());
        }
    }

    #[test]
    fn snapshot_preserves_binding_replays_original_and_bounds_candidates() {
        let root = case();
        let (adapter, store, owner, body, bundle) = exported(&root.join("sender"));
        let original = fs::read(adapter.editable_path()).unwrap();
        let original_receipt = fs::read(bundle.join("receipt.json")).unwrap();
        let first = store.capture_bound(1, "doc-a", MAX_BLOB as u64).unwrap();
        assert_eq!(first.bytes, original);
        store.bound_at(&first, &adapter.editable_path()).unwrap();
        // Later canonical bytes change through the existing writer. Snapshot and
        // accepted business operation must still replay their original result.
        let mut later = original.clone();
        later[24] = 17;
        save(&adapter, &store, &later);
        assert!(store.check_bound(&first).is_err());
        let mut dirty = owner.clone();
        dirty.dirty = true;
        dirty.revision = 2;
        let p = adapter
            .prepare_export(&store, dirty.clone(), Some(body.clone()))
            .unwrap();
        let outcome = adapter
            .publish(&store, dirty, &p.token, &body, fixture().1)
            .unwrap();
        assert_eq!(outcome.phase, "accepted");
        assert_eq!(fs::read(bundle.join("document.rpaint")).unwrap(), original);
        assert_eq!(
            fs::read(bundle.join("receipt.json")).unwrap(),
            original_receipt
        );
        assert_eq!(fs::read(adapter.editable_path()).unwrap(), later);
        let changed = body.replace("\"version\":1", "\"version\":1 ");
        assert!(
            adapter
                .prepare_export(&store, owner.clone(), Some(changed))
                .is_err()
        );
        let p1 = adapter
            .prepare_export(&store, owner.clone(), Some(body.clone()))
            .unwrap();
        let p2 = adapter
            .prepare_export(&store, owner.clone(), Some(body.clone()))
            .unwrap();
        assert!(
            adapter
                .prepare_export(&store, owner.clone(), Some(body.clone()))
                .is_err()
        );
        adapter.cancel(&owner.identity, &p1.token).unwrap();
        adapter.cancel(&owner.identity, &p2.token).unwrap();
        let mut wrong = owner.identity.clone();
        wrong.instance_id = uuid().unwrap();
        assert!(adapter.candidate_bytes(&wrong, &p1.token).is_err());
    }

    #[test]
    fn owner_identity_limits_and_unknown_members_fail_before_publication() {
        let root = case();
        let (adapter, store, owner) = setup(&root.join("sender"));
        let (bytes, content) = fixture();
        save(&adapter, &store, &bytes);
        for field in ["known", "dirty", "pending", "stroke", "busy", "recovery"] {
            let mut value = serde_json::to_value(&owner).unwrap();
            value[field] = (field != "known").into();
            let bad: Owner = serde_json::from_value(value).unwrap();
            assert!(
                adapter.prepare_export(&store, bad, None).is_err(),
                "{field}"
            );
            assert!(adapter.snapshots.names().unwrap().is_empty());
        }
        let p = adapter.prepare_export(&store, owner.clone(), None).unwrap();
        let business_body = body(&adapter, "export", &bytes, None);
        let mut wrong = owner.clone();
        wrong.identity.profile_id = uuid().unwrap();
        assert!(
            adapter
                .publish(&store, wrong, &p.token, &business_body, content.clone())
                .is_err()
        );
        let mut bad_content = content.clone();
        bad_content.width = 65;
        assert!(
            adapter
                .publish(&store, owner.clone(), &p.token, &business_body, bad_content)
                .is_err()
        );
        assert!(adapter.snapshots.names().unwrap().is_empty());
        let mut other_body: Business = business(&business_body).unwrap();
        other_body.source_pin = "3".repeat(40);
        assert!(
            adapter
                .publish(
                    &store,
                    owner.clone(),
                    &p.token,
                    std::str::from_utf8(&json(&other_body).unwrap()).unwrap(),
                    content
                )
                .is_err()
        );
        fs::write(adapter.root.path.join("unknown"), b"keep").unwrap();
        assert!(adapter.status(None).is_err());
        assert_eq!(
            fs::read(adapter.root.path.join("unknown")).unwrap(),
            b"keep"
        );
    }

    #[test]
    fn published_fsync_eio_and_enospc_injection_preserve_originals() {
        let root = case();
        let (adapter, store, owner) = setup(&root.join("sender"));
        let (bytes, content) = fixture();
        save(&adapter, &store, &bytes);
        let p = adapter.prepare_export(&store, owner.clone(), None).unwrap();
        let body1 = body(&adapter, "export", &bytes, None);
        *adapter.fault.lock().unwrap() = Some("parent_sync_eio");
        let first = adapter
            .publish(&store, owner.clone(), &p.token, &body1, content.clone())
            .unwrap();
        assert_eq!(first.phase, "published_unknown");
        assert!(adapter.status(None).unwrap().operation_unknown);
        *adapter.fault.lock().unwrap() = None;
        let p = adapter
            .prepare_export(&store, owner.clone(), Some(body1.clone()))
            .unwrap();
        let replay = adapter
            .publish(&store, owner.clone(), &p.token, &body1, content.clone())
            .unwrap();
        assert_eq!(replay.phase, "accepted");
        assert_eq!(first.receipt, replay.receipt);
        let p = adapter.prepare_export(&store, owner.clone(), None).unwrap();
        let body2 = body(&adapter, "export", &bytes, None);
        *adapter.fault.lock().unwrap() = Some("enospc");
        assert!(
            adapter
                .publish(&store, owner.clone(), &p.token, &body2, content)
                .unwrap_err()
                .contains("INJECTED_ENOSPC")
        );
        let stage = adapter
            .snapshots
            .path
            .join(format!(".stage-{}", business(&body2).unwrap().operation_id));
        let manifest: Manifest = parse(&fs::read(stage.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest.body, body2);
        assert_eq!(fs::read(adapter.editable_path()).unwrap(), bytes);
        *adapter.fault.lock().unwrap() = None;
        assert!(adapter.prepare_export(&store, owner, Some(body2)).is_err());
        assert!(stage.exists());
    }

    #[test]
    fn import_lost_ack_reader_closure_and_new_process_resume() {
        let root = case();
        let (sender, sender_store, _, _, snapshot) = exported(&root.join("sender"));
        let independent = root.join(snapshot.file_name().unwrap());
        fs::create_dir(&independent).unwrap();
        for file in ["document.rpaint", "manifest.json", "receipt.json"] {
            fs::copy(snapshot.join(file), independent.join(file)).unwrap();
        }
        let (receiver, store, owner) = setup(&root.join("receiver"));
        let selected = receiver.select_import(owner.clone(), &independent).unwrap();
        let (bytes, content) = fixture();
        let body = body(&receiver, "import", &bytes, selected.manifest.as_ref());
        *receiver.fault.lock().unwrap() = Some("after_import_write");
        assert!(
            receiver
                .import_write(
                    &store,
                    owner.clone(),
                    &selected.token,
                    &body,
                    content.clone()
                )
                .is_err()
        );
        assert_eq!(fs::read(receiver.editable_path()).unwrap(), bytes);
        let receipt_path = receiver
            .operations
            .path
            .join(business(&body).unwrap().operation_id)
            .join("receipt.json");
        assert!(!receipt_path.exists());
        fs::write(root.join("import-body.json"), &body).unwrap();
        let sender_original = fs::read(sender.editable_path()).unwrap();
        drop(store);
        drop(receiver);
        drop(sender_store);
        drop(sender);
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "paint_adapter::tests::restart_reader",
                "--nocapture",
            ])
            .env("PAINT_S1_RESTART_CASE", &root)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        println!("{}", String::from_utf8_lossy(&child.stdout));
        assert!(receipt_path.exists());
        assert_eq!(
            fs::read(root.join("sender/work/drawing.rpaint")).unwrap(),
            sender_original
        );
        assert_eq!(fs::read(snapshot.join("document.rpaint")).unwrap(), bytes);
        println!(
            "S1_ROUNDTRIP {}",
            serde_json::json!({"root":root,"sender":root.join("sender/work/drawing.rpaint"),"snapshot":snapshot.join("document.rpaint"),"independent":independent.join("document.rpaint"),"receiver":root.join("receiver/work/drawing.rpaint"),"body":body,"receipt":receipt_path,"parentPid":std::process::id()})
        );
    }

    #[test]
    #[ignore = "new-process helper invoked only by the owning roundtrip test"]
    fn restart_reader() {
        let root =
            PathBuf::from(std::env::var_os("PAINT_S1_RESTART_CASE").expect("own case required"));
        let body = fs::read_to_string(root.join("import-body.json")).unwrap();
        let (adapter, store, owner) = setup(&root.join("receiver"));
        let prepared = adapter.prepare_import_resume(owner.clone(), &body).unwrap();
        let (bytes, content) = fixture();
        let open = adapter
            .import_write(
                &store,
                owner.clone(),
                &prepared.token,
                &body,
                content.clone(),
            )
            .unwrap();
        assert_eq!(store.read_selected(&open.token).unwrap(), bytes);
        store
            .activate(2, "restored-reader".into(), Some(open.token), false)
            .unwrap();
        let mut installed = owner;
        installed.key = "restored-reader".into();
        installed.generation = 2;
        let result = adapter
            .finish_import(&store, installed.clone(), &prepared.token, &body, content)
            .unwrap();
        assert_eq!(result.phase, "accepted");
        let second = adapter
            .prepare_import_resume(installed.clone(), &body)
            .unwrap();
        let content = fixture().1;
        // Already imported target is read, never overwritten, on duplicate/lost ACK replay.
        let open = adapter
            .import_write(
                &store,
                installed.clone(),
                &second.token,
                &body,
                content.clone(),
            )
            .unwrap();
        assert_eq!(store.read_selected(&open.token).unwrap(), bytes);
        let replay = adapter
            .finish_import(&store, installed, &second.token, &body, content)
            .unwrap();
        assert_eq!(replay.receipt, result.receipt);
        println!("S1_NEW_PID {}", std::process::id());
    }

    #[test]
    fn operation_capacity_preserves_existing_replay() {
        let root = case();
        let (adapter, store, owner) = setup(&root.join("sender"));
        let (bytes, content) = fixture();
        save(&adapter, &store, &bytes);
        let mut first_body = String::new();
        for i in 0..MAX_OPERATIONS {
            let p = adapter.prepare_export(&store, owner.clone(), None).unwrap();
            let body = body(&adapter, "export", &bytes, None);
            adapter
                .publish(&store, owner.clone(), &p.token, &body, content.clone())
                .unwrap();
            if i == 0 {
                first_body = body;
            }
        }
        assert!(adapter.prepare_export(&store, owner.clone(), None).is_err());
        assert_eq!(adapter.snapshots.names().unwrap().len(), MAX_OPERATIONS);
        let p = adapter
            .prepare_export(&store, owner.clone(), Some(first_body.clone()))
            .unwrap();
        assert_eq!(
            adapter
                .publish(&store, owner, &p.token, &first_body, content)
                .unwrap()
                .phase,
            "accepted"
        );
    }

    #[test]
    fn root_replacement_and_real_permission_denial_are_preserved() {
        let root = case();
        let (adapter, store, owner) = setup(&root.join("sender"));
        let (bytes, content) = fixture();
        save(&adapter, &store, &bytes);
        let p = adapter.prepare_export(&store, owner.clone(), None).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&adapter.snapshots.path, fs::Permissions::from_mode(0o500))
                .unwrap();
            let result = adapter.publish(
                &store,
                owner,
                &p.token,
                &body(&adapter, "export", &bytes, None),
                content,
            );
            fs::set_permissions(&adapter.snapshots.path, fs::Permissions::from_mode(0o700))
                .unwrap();
            let cause = result.expect_err("real OS must deny creating the stage");
            assert!(
                cause.contains("Permission denied") || cause.contains("os error 13"),
                "{cause}"
            );
            println!("S1_REAL_PERMISSION {cause}");
        }
        assert_eq!(fs::read(adapter.editable_path()).unwrap(), bytes);
        fs::rename(&adapter.root.path, root.join("retained-original")).unwrap();
        fs::create_dir(root.join("sender")).unwrap();
        assert!(adapter.status(None).is_err());
        assert!(fs::read_dir(root.join("sender")).unwrap().next().is_none());
    }

    #[test]
    fn wrong_file_binding_foreign_bundle_and_changed_import_target_are_preserved() {
        let root = case();
        let (sender, sender_store, owner, _, snapshot) = exported(&root.join("sender"));
        let (bytes, content) = fixture();
        fs::create_dir(root.join("other")).unwrap();
        let other = root.join("other/drawing.rpaint");
        let target = sender_store.register_save(&other, 1, true).unwrap();
        let mut job = sender_store
            .claim_save(&target.token, bytes.len(), true)
            .unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(job.write(&bytes))
            .unwrap();
        job.commit().unwrap();
        assert!(sender.prepare_export(&sender_store, owner, None).is_err());
        assert_eq!(fs::read(sender.editable_path()).unwrap(), bytes);
        let (receiver, store, owner) = setup(&root.join("receiver"));
        let copy = root.join(snapshot.file_name().unwrap());
        fs::create_dir(&copy).unwrap();
        for name in ["document.rpaint", "manifest.json", "receipt.json"] {
            fs::copy(snapshot.join(name), copy.join(name)).unwrap();
        }
        let p = receiver.select_import(owner.clone(), &copy).unwrap();
        let body = body(&receiver, "import", &bytes, p.manifest.as_ref());
        *receiver.fault.lock().unwrap() = Some("after_import_write");
        assert!(
            receiver
                .import_write(&store, owner.clone(), &p.token, &body, content.clone())
                .is_err()
        );
        let mut foreign = bytes.clone();
        foreign[24] = 33;
        fs::write(receiver.editable_path(), &foreign).unwrap();
        *receiver.fault.lock().unwrap() = None;
        let resume = receiver
            .prepare_import_resume(owner.clone(), &body)
            .unwrap();
        assert!(
            receiver
                .import_write(&store, owner.clone(), &resume.token, &body, content)
                .err()
                .unwrap()
                .contains("TARGET_MISMATCH")
        );
        assert_eq!(fs::read(receiver.editable_path()).unwrap(), foreign);
        let future = root.join("future");
        fs::create_dir(&future).unwrap();
        let bad = future.join(snapshot.file_name().unwrap());
        fs::create_dir(&bad).unwrap();
        for name in ["document.rpaint", "manifest.json", "receipt.json"] {
            fs::copy(snapshot.join(name), bad.join(name)).unwrap();
        }
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(bad.join("manifest.json")).unwrap()).unwrap();
        manifest["version"] = 2.into();
        fs::write(
            bad.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let (empty, _, empty_owner) = setup(&root.join("empty"));
        assert!(empty.select_import(empty_owner.clone(), &bad).is_err());
        manifest["version"] = 1.into();
        fs::write(
            bad.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::rename(
            bad.join("document.rpaint"),
            future.join("retained-document.rpaint"),
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, bad.join("document.rpaint")).unwrap();
        assert!(empty.select_import(empty_owner, &bad).is_err());
        assert_eq!(fs::read(&other).unwrap(), bytes);
    }
}
