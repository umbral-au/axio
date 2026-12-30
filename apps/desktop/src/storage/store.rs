// One file of saved data, held by one window. It is read whole and replaced whole.
use super::*;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;

#[derive(PartialEq)]
pub(crate) struct Version {
    dev: u64,
    inode: u64,
    modified: SystemTime,
    size: u64,
}

impl Version {
    fn read(path: &Path, meta: &fs::Metadata) -> io::Result<Self> {
        if !safe_file(path, meta) {
            return Err(reject());
        }
        #[cfg(unix)]
        let (dev, inode) = (meta.dev(), meta.ino());
        #[cfg(windows)]
        let (dev, inode, _) = crate::disk::info(&crate::disk::read(path)?)?;
        Ok(Self {
            dev,
            inode,
            modified: meta.modified()?,
            size: meta.len(),
        })
    }
}

pub(crate) struct Store {
    pub(crate) version: Option<Version>,
    pub(crate) layout: Option<(Layout, u64)>,
    pub(crate) expired_layout: Option<Layout>,
    pub(crate) layout_enabled: bool,
    pub(crate) latest_batch: u64,
    pub(crate) path: PathBuf,
    pub(crate) directory: File,
    #[cfg(windows)]
    _lease: File,
    pub(crate) entries: BTreeMap<String, (Draft, u64)>,
    // A still-open draft must not come back to life on the tick after expiry.
    pub(crate) expired: BTreeMap<String, String>,
    pub(crate) excluded: Excluded,
    pub(crate) closed: bool,
}

#[cfg(unix)]
impl Drop for Store {
    fn drop(&mut self) {
        // A concurrently starting child can keep a duplicate until exec.
        // Release our flock now so an immediate reopen can take the lease.
        let _ = self.directory.unlock();
    }
}

/// Whether the file was read, but makes no sense.
pub(crate) fn damaged(error: &io::Error) -> bool {
    use io::ErrorKind::{InvalidData, UnexpectedEof};
    matches!(error.kind(), InvalidData | UnexpectedEof)
}

impl Store {
    pub(crate) fn lock_at(data: &Path, root: &Path, location: Location) -> io::Result<Self> {
        let mut dir = location.path(data, root);
        dir.pop();
        Self::acquire(data, Some(root), location, dir)
    }

    pub(crate) fn acquire(
        data: &Path,
        root: Option<&Path>,
        location: Location,
        dir: PathBuf,
    ) -> io::Result<Self> {
        if !data.is_absolute()
            || root.is_some_and(|r| !r.is_absolute())
            || data
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(reject());
        }
        if let Some(root) = root {
            apart(data, root)?;
        }
        for p in [data, &data.join("desktop"), &data.join(location.0), &dir] {
            if !p.try_exists()? {
                let mut b = fs::DirBuilder::new();
                #[cfg(unix)]
                b.mode(0o700);
                b.recursive(p == data).create(p)?;
            }
            let meta = p.symlink_metadata()?;
            let canonical = p.canonicalize()?;
            if !meta.is_dir()
                || !private(&meta, if p == data { 0o022 } else { 0o077 })
                || root.is_some_and(|r| canonical.starts_with(r))
            {
                return Err(reject());
            }
        }
        #[cfg(windows)]
        let (lock, lease) = windows::lock(&dir)?;
        #[cfg(unix)]
        let lock = File::open(&dir)?;
        #[cfg(unix)]
        lock.try_lock()
            .map_err(|_| io::Error::other("Another window is using these drafts."))?;
        let path = dir.canonicalize()?.join(location.1);
        let store = Self {
            path,
            directory: lock,
            #[cfg(windows)]
            _lease: lease,
            version: None,
            layout: None,
            expired_layout: None,
            layout_enabled: false,
            latest_batch: 0,
            entries: BTreeMap::new(),
            expired: BTreeMap::new(),
            excluded: Excluded::default(),
            closed: false,
        };
        store.remove("pending")?;
        Ok(store)
    }

    pub(crate) fn document(&mut self, cap: u64) -> io::Result<Option<Value>> {
        let doc = self.contents(cap)?;
        if let Some(doc) = &doc
            && (doc["version"] != 1 || doc["project"] != self.id())
        {
            // Only a file that says so is from a newer Axio or another
            // project. Without that it is damaged.
            let newer = doc["version"].as_f64().is_some_and(|version| version > 1.0);
            let project = doc["project"].as_str();
            let theirs = project.is_some_and(|project| project != self.id());
            return Err(match newer || theirs {
                true => io::Error::new(io::ErrorKind::Unsupported, reject()),
                false => io::Error::new(io::ErrorKind::InvalidData, reject()),
            });
        }
        Ok(doc)
    }

    // The same from any version of Axio.
    pub(super) fn contents(&mut self, cap: u64) -> io::Result<Option<Value>> {
        let file = match crate::disk::read(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        let meta = file.metadata()?;
        if !safe_file(&self.path, &meta) || meta.len() > cap {
            return Err(reject());
        }
        self.version = Some(Version::read(&self.path, &meta)?);
        let mut raw = Vec::with_capacity(meta.len() as usize);
        file.take(cap + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 != meta.len() {
            return Err(reject());
        }
        // It was read whole. If Windows can't open it, it is damaged, like text
        // that is no document.
        #[cfg(windows)]
        let raw = windows::protect(raw, false)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Some(serde_json::from_slice(&raw)?))
    }

    pub(crate) fn id(&self) -> &str {
        self.path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
    }

    pub(crate) fn sync_directory(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            self.directory.sync_all()
        }
        #[cfg(windows)]
        {
            self.validate()
        }
    }

    fn validate(&self) -> io::Result<()> {
        let dir = self.path.parent().unwrap();
        let meta = dir.symlink_metadata()?;
        #[cfg(unix)]
        let same = {
            let lock = self.directory.metadata()?;
            meta.ino() == lock.ino() && meta.dev() == lock.dev()
        };
        #[cfg(windows)]
        let same =
            crate::disk::info(&self.directory)? == crate::disk::info(&crate::disk::read(dir)?)?;
        if self.closed
            || !meta.is_dir()
            || !private(&meta, 0o077)
            || !same
            || dir.canonicalize()? != dir
        {
            return Err(reject());
        }
        Ok(())
    }

    pub(crate) fn remove(&self, name: &str) -> io::Result<()> {
        self.validate()?;
        let path = self.path.with_file_name(name);
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Ok(meta) if safe_file(&path, &meta) => {
                fs::remove_file(path)?;
                self.sync_directory()
            }
            _ => Err(reject()),
        }
    }

    pub(crate) fn preflight_erase(&self) -> io::Result<()> {
        self.validate()?;
        match self.path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Ok(m) if safe_file(&self.path, &m) => Ok(()),
            _ => Err(reject()),
        }
    }

    pub(crate) fn erase(&mut self) -> io::Result<()> {
        self.remove(
            self.path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(reject)?,
        )?;
        self.closed = true;
        self.entries.clear();
        Ok(())
    }

    pub(crate) fn unchanged(&self) -> io::Result<()> {
        self.validate()?;
        let disk = match self.path.symlink_metadata() {
            Ok(m) => Some(Version::read(&self.path, &m)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            _ => return Err(reject()),
        };
        if self.version != disk {
            return Err(reject());
        }
        Ok(())
    }

    pub(crate) fn replace(&self, doc: &Value, cap: u64) -> io::Result<Option<Version>> {
        self.unchanged()?;
        let bytes = serde_json::to_vec(doc)?;
        #[cfg(windows)]
        let bytes = windows::protect(bytes, true)?;
        if bytes.len() as u64 > cap {
            return Err(reject());
        }
        let temp = self.path.with_file_name("pending");
        let mut out = crate::disk::create(&temp)?;
        let result = (|| {
            out.write_all(&bytes)?;
            out.sync_all()?;
            self.unchanged()?;
            fs::rename(&temp, &self.path)?;
            self.sync_directory()?;
            Ok(Some(Version::read(&self.path, &out.metadata()?)?))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}
