//! Native pilot storage, outside the guest and its pure transitions.
//! Keep the trusted pin on independent storage outside the backup domain.
//! No directory scan or automatic initialization.
use sacco_ledger_core::transition::register::savings::checkpoint::{Head, Record};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Implement with the host's authenticated encryption and managed keys.
/// Never pass through plaintext or store the key with the backup.
pub trait Protection {
    fn seal(&self, private: &[u8]) -> io::Result<Vec<u8>>;
    fn open(&self, protected: &[u8]) -> io::Result<Vec<u8>>;
}

const MAX_PROTECTED: usize = 4096;
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The caller must own and control the directory and its ancestors.
pub struct Store<P> {
    directory: PathBuf,
    authority: PathBuf,
    protection: P,
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

impl<P: Protection> Store<P> {
    pub fn new(directory: &Path, authority: &Path, protection: P) -> io::Result<Self> {
        fn private(path: &Path) -> io::Result<PathBuf> {
            let metadata = path.symlink_metadata()?;
            if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            path.canonicalize()
        }
        let directory = private(directory)?;
        let authority = private(authority)?;
        if directory.starts_with(&authority) || authority.starts_with(&directory) {
            return Err(invalid());
        }
        Ok(Self {
            directory,
            authority,
            protection,
        })
    }

    /// Provision once after reconciliation. A missing pin in an already
    /// provisioned directory requires recovery, never automatic enrollment.
    pub fn provision(&self, record: &Record) -> io::Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        let lock = File::open(&self.authority)?;
        lock.lock()?;
        let pins = self.authority.join("savings");
        fs::DirBuilder::new().mode(0o700).create(&pins)?;
        lock.sync_all()?;
        self.stage(record)?;
        self.write(&pins.join("head"), &record.head())
    }

    pub fn head(&self) -> io::Result<Head> {
        self.read_protected(&self.authority.join("savings/head"))?
            .try_into()
            .map_err(|_| invalid())
    }

    /// Writers share the same authority lock. Only advance after a durable
    /// stage. On any ambiguous error, reopen and recover before retrying.
    pub fn commit(&self, expected: Head, next: &Record) -> io::Result<()> {
        let lock = File::open(&self.authority)?;
        lock.lock()?;
        if self.head()? != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.stage(next)?;
        self.write(&self.authority.join("savings/head"), &next.head())
    }

    fn path(&self, head: Head) -> PathBuf {
        use std::fmt::Write as _;
        let mut name = String::with_capacity(64);
        for byte in head {
            write!(&mut name, "{byte:02x}").expect("writing to String");
        }
        self.directory.join(name)
    }

    /// Stage and sync a protected copy BEFORE comparing and advancing the
    /// independent ledger head. A crash or losing writer leaves only an
    /// unreferenced file. A retry can stage the same content again.
    pub fn stage(&self, record: &Record) -> io::Result<()> {
        self.write(&self.path(record.head()), record.bytes())
    }

    fn write(&self, destination: &Path, data: &[u8]) -> io::Result<()> {
        let directory = destination.parent().ok_or_else(invalid)?;
        let protected = self.protection.seal(data)?;
        if protected.is_empty()
            || protected.len() > MAX_PROTECTED
            || self.protection.open(&protected)? != data
        {
            return Err(invalid());
        }
        let (path, mut file) = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(".pending-{}-{n}", std::process::id()));
            match OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        file.write_all(&protected)?;
        file.sync_all()?;
        drop(file);
        fs::rename(path, destination)?;
        File::open(directory)?.sync_all()?;
        if self.read_protected(destination)? != data {
            return Err(invalid());
        }
        Ok(())
    }

    /// Only the core recovery checks can authorize these bytes for use.
    pub fn read(&self, head: Head) -> io::Result<Vec<u8>> {
        self.read_protected(&self.path(head))
    }

    fn read_protected(&self, path: &Path) -> io::Result<Vec<u8>> {
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid());
        }
        let mut protected = Vec::new();
        File::open(path)?
            .take((MAX_PROTECTED + 1) as u64)
            .read_to_end(&mut protected)?;
        if protected.is_empty() || protected.len() > MAX_PROTECTED {
            return Err(invalid());
        }
        self.protection.open(&protected)
    }
}
