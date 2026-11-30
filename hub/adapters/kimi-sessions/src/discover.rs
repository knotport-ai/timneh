//! Finding the conversation transcripts under the Kimi data folder:
//! `agents/<agent>/memory/transcripts/days/<YYYY-MM-DD>/conv-<id>.jsonl`.
//! A conversation that goes on over several days has a file under each of
//! those days, all with the same name.

use std::fs;
use std::path::{Path, PathBuf};

use timneh_adapter_kit::filecursor::FileKey;
use timneh_adapter_kit::time;

#[derive(Debug, Clone)]
pub struct Transcript {
    pub path: PathBuf,
    /// The path relative to the folder, with `/` separators: the identity.
    pub rel: String,
    /// The conversation: the file name without `.jsonl`.
    pub conversation: String,
    /// The day folder's name.
    pub day: String,
    /// The day as a count of days since the epoch.
    pub day_number: i64,
    pub mtime_ms: i64,
    /// When the file was created here (its modification time where the
    /// system does not say). Files are read oldest first.
    pub created_ms: i64,
    pub size: u64,
}

impl Transcript {
    /// The file as the cursor knows it.
    pub fn key(&self) -> FileKey {
        FileKey::new(&self.rel, self.created_ms, self.mtime_ms)
    }
}

/// Days since the epoch of a `YYYY-MM-DD` folder name.
fn day_number(day: &str) -> Option<i64> {
    if day.len() != 10 {
        return None;
    }
    time::parse_rfc3339_ms(&format!("{day}T00:00:00Z")).map(|ms| ms.div_euclid(86_400_000))
}

/// The conversation of a file named `name`, if it is a transcript.
fn conversation_of(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".jsonl")?;
    (stem.len() > 5 && stem.starts_with("conv-")).then(|| stem.to_string())
}

fn entry(path: PathBuf, agent: &str, day: &str, file: &str) -> Option<Transcript> {
    let conversation = conversation_of(file)?;
    let day_number = day_number(day)?;
    let md = fs::metadata(&path).ok()?;
    if !md.is_file() {
        return None;
    }
    let mtime_ms = md.modified().map(time::system_ms).unwrap_or(0);
    let created_ms = md.created().map(time::system_ms).unwrap_or(mtime_ms);
    Some(Transcript {
        rel: format!("agents/{agent}/memory/transcripts/days/{day}/{file}"),
        path,
        conversation,
        day: day.to_string(),
        day_number,
        mtime_ms,
        created_ms,
        size: md.len(),
    })
}

fn names(p: &Path, dirs: bool) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() == dirs))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// The transcripts folder of each agent.
pub fn transcript_folders(root: &Path) -> Vec<PathBuf> {
    names(&root.join("agents"), true)
        .into_iter()
        .map(|a| root.join("agents").join(a).join("memory/transcripts"))
        .filter(|p| p.is_dir())
        .collect()
}

/// The transcript at `path`, if it is one, as [`list`] would give it.
pub fn one(root: &Path, path: &Path) -> Option<Transcript> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    match parts.as_slice() {
        [a, agent, m, t, d, day, file]
            if a == "agents" && m == "memory" && t == "transcripts" && d == "days" =>
        {
            entry(path.to_path_buf(), agent, day, file)
        }
        _ => None,
    }
}

/// Every transcript under the folder, oldest created first.
pub fn list(root: &Path) -> Vec<Transcript> {
    let mut out = Vec::new();
    for agent in names(&root.join("agents"), true) {
        let days = root
            .join("agents")
            .join(&agent)
            .join("memory/transcripts/days");
        for day in names(&days, true) {
            for file in names(&days.join(&day), false) {
                out.extend(entry(days.join(&day).join(&file), &agent, &day, &file));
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
    fn names_and_days() {
        assert_eq!(
            conversation_of("conv-abc.jsonl").as_deref(),
            Some("conv-abc")
        );
        assert!(conversation_of("conv-.jsonl").is_none());
        assert!(conversation_of("notes.jsonl").is_none());
        assert_eq!(day_number("1970-01-02"), Some(1));
        assert!(day_number("2026-1-2").is_none());
        assert!(day_number("someday!!!").is_none());
    }
}
