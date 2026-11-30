//! Each adapter invocation runs in its own process. Pin its working directory
//! for one read batch or save. Relative operations then address the same
//! directory even if the configured name is replaced. The kit's input thread
//! only watches stdin. Project detection happens before entering the journal.
#[cfg(unix)]
use std::fs::File;
#[cfg(any(unix, windows))]
use std::fs::OpenOptions;
use std::io;
use std::path::Path;

pub struct Directory {
    #[cfg(unix)]
    previous: File,
    #[cfg(windows)]
    previous: std::path::PathBuf,
    #[cfg(windows)]
    pinned: same_file::Handle,
}

#[cfg(unix)]
fn enter_file(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // fchdir borrows the descriptor and does not take ownership of it.
    if unsafe { libc::fchdir(file.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl Directory {
    #[cfg(unix)]
    pub fn enter(path: &Path) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        let previous = File::open(".")?;
        enter_file(&directory)?;
        Ok(Self { previous })
    }

    #[cfg(windows)]
    pub fn enter(path: &Path) -> io::Result<Self> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        // Open the directory itself, reject reparse points, and deny deletion
        // or renaming while it is in use. Retain the handle through the batch.
        const BACKUP_SEMANTICS: u32 = 0x02000000;
        const OPEN_REPARSE_POINT: u32 = 0x00200000;
        const REPARSE_POINT: u32 = 0x400;
        const SHARE_READ_WRITE: u32 = 3;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
            .share_mode(SHARE_READ_WRITE)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::other("expected a regular directory"));
        }
        let guard = Self {
            previous: std::env::current_dir()?,
            pinned: same_file::Handle::from_file(file)?,
        };
        std::env::set_current_dir(path)?;
        if same_file::Handle::from_path(".")? != guard.pinned {
            return Err(io::Error::other("journal directory changed"));
        }
        Ok(guard)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        #[cfg(unix)]
        let _ = enter_file(&self.previous);
        #[cfg(windows)]
        let _ = std::env::set_current_dir(&self.previous);
    }
}
