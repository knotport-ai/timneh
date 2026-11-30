//! Finding the session files under `<folder>/projects`.
//!
//! - `projects/<dir>/<session id>.jsonl`: one session, where `<dir>` names
//!   the session's working directory.
//! - `projects/<dir>/<session id>.file-rollback.ndjson` and
//!   `projects/<dir>/<session id>/tool-results/`: file backups and the full
//!   output of tool calls, which are not read.

use std::fs;
use std::path::{Path, PathBuf};

use timneh_adapter_kit::filecursor::FileKey;
use timneh_adapter_kit::time;

#[derive(Debug, Clone)]
pub struct SessionFile {
    pub path: PathBuf,
    /// The path relative to `projects`, with `/` separators: the identity.
    pub rel: String,
    /// The session id: the file name without `.jsonl`.
    pub session: String,
    pub mtime_ms: i64,
    /// When the file was created here (its modification time where the
    /// system does not say). Files are read oldest first.
    pub created_ms: i64,
    pub size: u64,
}

impl SessionFile {
    /// The file as the cursor knows it.
    pub fn key(&self) -> FileKey {
        FileKey::new(&self.rel, self.created_ms, self.mtime_ms)
    }
}

fn entry(path: PathBuf, rel: String, session: String) -> Option<SessionFile> {
    let md = fs::metadata(&path).ok()?;
    if !md.is_file() || session.is_empty() {
        return None;
    }
    let mtime_ms = md.modified().map(time::system_ms).unwrap_or(0);
    let created_ms = md.created().map(time::system_ms).unwrap_or(mtime_ms);
    Some(SessionFile {
        path,
        rel,
        session,
        mtime_ms,
        created_ms,
        size: md.len(),
    })
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The session id of a file named `name`, if it is a session file.
fn session_of(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".jsonl")?;
    (!stem.is_empty() && !stem.starts_with('.')).then(|| stem.to_string())
}

/// The session file at `path`, if it is one, as [`list`] would give it.
pub fn one(projects: &Path, path: &Path) -> Option<SessionFile> {
    let rel = path.strip_prefix(projects).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let [dir, file] = parts.as_slice() else {
        return None;
    };
    let session = session_of(file)?;
    entry(path.to_path_buf(), format!("{dir}/{file}"), session)
}

/// Every session file under `projects`, oldest created first.
pub fn list(projects: &Path) -> Vec<SessionFile> {
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = fs::read_dir(projects)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for dir in dirs {
        let d = name(&dir);
        let mut files: Vec<PathBuf> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        for f in files {
            let n = name(&f);
            if let Some(session) = session_of(&n) {
                out.extend(entry(f, format!("{d}/{n}"), session));
            }
        }
    }
    out.sort_by(|a, b| {
        a.created_ms
            .cmp(&b.created_ms)
            .then_with(|| a.rel.cmp(&b.rel))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_names() {
        assert_eq!(session_of("abc.jsonl").as_deref(), Some("abc"));
        assert!(session_of("abc.file-rollback.ndjson").is_none());
        assert!(session_of(".jsonl").is_none());
        assert!(session_of("notes.txt").is_none());
    }
}
