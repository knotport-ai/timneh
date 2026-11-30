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
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("credential file path must be absolute".into());
    }

    let metadata = fs::metadata(path).map_err(|_| "cannot access credential file")?;
    if !metadata.is_file() {
        return Err("credential path must be a regular file".into());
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
        .map_err(|_| "cannot open credential file")?;
    if !file
        .metadata()
        .map_err(|_| "cannot access credential file")?
        .is_file()
    {
        return Err("credential path must be a regular file".into());
    }

    let mut bytes = Vec::new();
    file.take(MAX_CREDENTIAL_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read credential file")?;
    if bytes.len() as u64 > MAX_CREDENTIAL_BYTES {
        return Err("credential file exceeds size limit".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "credential file contains invalid JSON".into())
}
