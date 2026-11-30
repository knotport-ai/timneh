//! Finding the session files under `<folder>/projects`.
//!
//! - `projects/<dir>/<session id>.jsonl`: a session.
//! - `projects/<dir>/<session id>/subagents/agent-<id>.jsonl`: one subagent,
//!   with `agent-<id>.meta.json` beside it.
//! - `projects/<dir>/<session id>/subagents/workflows/<run>/agent-<id>.jsonl`:
//!   agents run by a workflow; one file can hold many agents.

use std::fs;
use std::path::{Path, PathBuf};

use timneh_adapter_kit::filecursor::FileKey;
use timneh_adapter_kit::{Value, serde_json, time};

#[derive(Debug, Clone, PartialEq)]
pub enum FileKind {
    Main,
    /// A subagent; `agent` is the id from the file name.
    Sub {
        agent: String,
    },
    Workflow,
}

#[derive(Debug, Clone)]
pub struct SessionFile {
    pub path: PathBuf,
    /// The path relative to `projects`, with `/` separators: the identity.
    pub rel: String,
    pub kind: FileKind,
    /// The session the file belongs to (its own id, or the parent folder's).
    pub session: String,
    pub mtime_ms: i64,
    /// When the file was created here (its modification time where the
    /// system does not say). Files are read oldest first, so an item copied
    /// into a later file reaches the node from its first file first.
    pub created_ms: i64,
    pub size: u64,
}

impl SessionFile {
    /// The file as the cursor knows it.
    pub fn key(&self) -> FileKey {
        FileKey::new(&self.rel, self.created_ms, self.mtime_ms)
    }

    /// The key of the thread most lines of this file belong to.
    pub fn own_thread(&self) -> Option<String> {
        match &self.kind {
            FileKind::Main => Some(self.session.clone()),
            FileKind::Sub { agent } => Some(format!("{}/{agent}", self.session)),
            FileKind::Workflow => None,
        }
    }

    /// The `.meta.json` beside a subagent's file.
    pub fn meta(&self) -> Option<Value> {
        if !matches!(self.kind, FileKind::Sub { .. }) {
            return None;
        }
        let p = self.path.with_extension("meta.json");
        let text = fs::read_to_string(p).ok()?;
        serde_json::from_str(&text).ok()
    }
}

fn stem(p: &Path) -> Option<String> {
    p.file_stem().map(|s| s.to_string_lossy().into_owned())
}

fn entry(path: PathBuf, rel: String, kind: FileKind, session: String) -> Option<SessionFile> {
    let md = fs::metadata(&path).ok()?;
    if !md.is_file() {
        return None;
    }
    let mtime_ms = md.modified().map(time::system_ms).unwrap_or(0);
    let created_ms = md.created().map(time::system_ms).unwrap_or(mtime_ms);
    Some(SessionFile {
        created_ms,
        path,
        rel,
        kind,
        session,
        mtime_ms,
        size: md.len(),
    })
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn jsonl(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    v.sort();
    v
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The session file at `path`, if it is one, as [`list`] would give it.
pub fn one(projects: &Path, path: &Path, children: bool) -> Option<SessionFile> {
    let rel = path.strip_prefix(projects).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let file = parts.last()?;
    if !file.ends_with(".jsonl") {
        return None;
    }
    let stem = file.trim_end_matches(".jsonl").to_string();
    let (kind, session) = match parts.as_slice() {
        [_, _] => (FileKind::Main, stem),
        [_, session, sub, _] if sub == "subagents" && children => {
            let agent = stem.strip_prefix("agent-").unwrap_or(&stem).to_string();
            (FileKind::Sub { agent }, session.clone())
        }
        [_, session, sub, wf, _, _] if sub == "subagents" && wf == "workflows" && children => {
            (FileKind::Workflow, session.clone())
        }
        _ => return None,
    };
    entry(path.to_path_buf(), parts.join("/"), kind, session)
}

/// Every session file under `projects`, oldest created first.
pub fn list(projects: &Path, children: bool) -> Vec<SessionFile> {
    let mut out = Vec::new();
    for dir in dirs(projects) {
        let d = name(&dir);
        for f in jsonl(&dir) {
            if let Some(s) = stem(&f) {
                let rel = format!("{d}/{}", name(&f));
                out.extend(entry(f, rel, FileKind::Main, s));
            }
        }
        if !children {
            continue;
        }
        for sdir in dirs(&dir) {
            let session = name(&sdir);
            let subs = sdir.join("subagents");
            for f in jsonl(&subs) {
                let agent = stem(&f).unwrap_or_default();
                let agent = agent.strip_prefix("agent-").unwrap_or(&agent).to_string();
                let rel = format!("{d}/{session}/subagents/{}", name(&f));
                out.extend(entry(f, rel, FileKind::Sub { agent }, session.clone()));
            }
            for run in dirs(&subs.join("workflows")) {
                let r = name(&run);
                for f in jsonl(&run) {
                    let rel = format!("{d}/{session}/subagents/workflows/{r}/{}", name(&f));
                    out.extend(entry(f, rel, FileKind::Workflow, session.clone()));
                }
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
