//! Read-only adapters for explicitly selected connected-app sources.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::time::Instant;

use serde_json::Value;
use timneh_adapter_kit::{Collect, Error, Record, Thread};

mod gmail;
mod http;
mod resources;
mod slack;

pub use resources::Linger;

trait Batch {
    fn available(&self) -> bool;
    fn write(&mut self, thread: Option<Thread>, record: Record) -> Result<(), Error>;
}

struct CollectionBatch<'a> {
    call: &'a mut Collect,
    deadline: Instant,
}

impl Batch for CollectionBatch<'_> {
    fn available(&self) -> bool {
        !self.call.stopping() && !self.call.full() && Instant::now() < self.deadline
    }

    fn write(&mut self, thread: Option<Thread>, record: Record) -> Result<(), Error> {
        if let Some(thread) = thread
            && !self.call.thread_written(&thread.key)
        {
            self.call.thread(&thread)?;
        }
        self.call.record(record)?;
        Ok(())
    }
}

const MAX_CREDENTIAL_BYTES: u64 = 64 * 1024;

/// Load JSON from the source's selected credential file without exposing its
/// path or contents in diagnostics.
pub fn credentials(path: &str) -> Result<Value, String> {
    load_private_json(path).map_err(|problem| problem.message().into())
}

/// Why a local JSON file could not be loaded. No variant holds the path or
/// any of the file's contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadProblem {
    NotAbsolute,
    Missing,
    Unreadable(&'static str),
    TooLarge,
    InvalidJson,
}

impl LoadProblem {
    fn message(self) -> &'static str {
        match self {
            Self::NotAbsolute => "credential file path must be absolute",
            Self::Missing => "cannot access credential file",
            Self::Unreadable(message) => message,
            Self::TooLarge => "credential file exceeds size limit",
            Self::InvalidJson => "credential file contains invalid JSON",
        }
    }
}

pub(crate) fn load_private_json(path: &str) -> Result<Value, LoadProblem> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err(LoadProblem::NotAbsolute);
    }

    let metadata = fs::metadata(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => LoadProblem::Missing,
        _ => LoadProblem::Unreadable("cannot access credential file"),
    })?;
    if !metadata.is_file() {
        return Err(LoadProblem::Unreadable(
            "credential path must be a regular file",
        ));
    }

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // An intervening replacement with a pipe cannot block collection.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|_| LoadProblem::Unreadable("cannot open credential file"))?;
    if !file
        .metadata()
        .map_err(|_| LoadProblem::Unreadable("cannot access credential file"))?
        .is_file()
    {
        return Err(LoadProblem::Unreadable(
            "credential path must be a regular file",
        ));
    }

    let mut bytes = Vec::new();
    file.take(MAX_CREDENTIAL_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| LoadProblem::Unreadable("cannot read credential file"))?;
    if bytes.len() as u64 > MAX_CREDENTIAL_BYTES {
        return Err(LoadProblem::TooLarge);
    }
    serde_json::from_slice(&bytes).map_err(|_| LoadProblem::InvalidJson)
}

/// Whether only the current user can read the file: no group or other
/// permission bits, and owned by this user. `None` where the platform has no
/// such modes.
pub(crate) fn private_file(path: &str) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::metadata(path).ok()?;
        // SAFETY: geteuid only reads the process's effective user ID.
        let owner = unsafe { libc::geteuid() };
        Some(metadata.mode() & 0o077 == 0 && metadata.uid() == owner)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}
