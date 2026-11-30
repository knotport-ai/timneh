//! Finding rollout files under `<folder>/sessions/YYYY/MM/DD/` and
//! `<folder>/archived_sessions/`.
//!
//! A rollout is `rollout-<time>-<thread id>.jsonl`, or the same name with a
//! rollout id appended (`_<rollout id>`) for a reverted thread. A file
//! untouched for a week is compressed to `<name>.zst`; when both forms
//! exist, the plain one is current.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use timneh_adapter_kit::filecursor::FileKey;
use timneh_adapter_kit::time;

#[derive(Debug, Clone)]
pub struct Rollout {
    pub path: PathBuf,
    /// The plain file name, without `.zst`: the identity in the cursor.
    pub name: String,
    pub compressed: bool,
    pub mtime_ms: i64,
    /// When this file was created (its modification time where the system
    /// does not say): the order passes visit files in.
    pub born_ms: i64,
    pub size: u64,
}

impl Rollout {
    /// The file as the cursor knows it. A compressed file holds exactly the
    /// bytes of a file that was already cold, so writing it does not count
    /// as a change; it is read again only when it was created after the
    /// cursor's last pass.
    pub fn key(&self) -> FileKey {
        FileKey::new(&self.name, self.born_ms, self.change_time())
    }

    /// The thread id in the file name.
    pub fn thread_id(&self) -> Option<&str> {
        thread_id_of(&self.name)
    }

    /// The decoded bytes of the file, from the start.
    pub fn open(&self) -> std::io::Result<Box<dyn Read>> {
        let f = File::open(&self.path)?;
        if self.compressed {
            Ok(Box::new(zstd::stream::read::Decoder::with_buffer(
                BufReader::with_capacity(1 << 16, f),
            )?))
        } else {
            Ok(Box::new(f))
        }
    }

    /// The modification time to judge changes by. A compressed file holds
    /// exactly the bytes of a file that was already cold, so writing it does
    /// not count as a change.
    pub fn change_time(&self) -> i64 {
        if self.compressed { 0 } else { self.mtime_ms }
    }
}

/// `rollout-2026-01-02T03-04-05-<uuid>[_<uuid>].jsonl` gives `<uuid>`.
pub fn thread_id_of(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    // The time is `YYYY-MM-DDThh-mm-ss`, 19 characters, then a hyphen.
    let ids = rest.get(20..)?;
    let id = ids.split('_').next()?;
    (id.len() == 36).then_some(id)
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => walk(&p, depth - 1, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

/// The rollout at `path` (plain or compressed), as [`list`] would give it:
/// the plain form when both exist.
pub fn one(path: &Path) -> Option<Rollout> {
    let file = path.file_name()?.to_string_lossy().into_owned();
    let name = file.strip_suffix(".zst").unwrap_or(&file).to_string();
    if !name.starts_with("rollout-") || !name.ends_with(".jsonl") {
        return None;
    }
    let dir = path.parent()?;
    let (p, compressed) = [
        (dir.join(&name), false),
        (dir.join(format!("{name}.zst")), true),
    ]
    .into_iter()
    .find(|(p, _)| p.is_file())?;
    let md = fs::metadata(&p).ok()?;
    Some(Rollout {
        mtime_ms: md.modified().map(time::system_ms).unwrap_or(0),
        born_ms: md
            .created()
            .or_else(|_| md.modified())
            .map(time::system_ms)
            .unwrap_or(0),
        size: md.len(),
        path: p,
        name,
        compressed,
    })
}

/// Every rollout, one per plain name, sorted oldest first.
pub fn list(folder: &Path) -> Vec<Rollout> {
    let mut paths = Vec::new();
    walk(&folder.join("sessions"), 3, &mut paths);
    walk(&folder.join("archived_sessions"), 0, &mut paths);
    let mut by_name: HashMap<String, Rollout> = HashMap::new();
    for path in paths {
        let Some(file) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let (name, compressed) = match file.strip_suffix(".zst") {
            Some(n) => (n.to_string(), true),
            None => (file, false),
        };
        if !name.starts_with("rollout-") || !name.ends_with(".jsonl") {
            continue;
        }
        let Ok(md) = fs::metadata(&path) else {
            continue;
        };
        let r = Rollout {
            mtime_ms: md.modified().map(time::system_ms).unwrap_or(0),
            born_ms: md
                .created()
                .or_else(|_| md.modified())
                .map(time::system_ms)
                .unwrap_or(0),
            size: md.len(),
            path,
            name: name.clone(),
            compressed,
        };
        let replace = match by_name.get(&name) {
            None => true,
            // Plain wins over compressed; between equals, the newer one.
            Some(old) => {
                (old.compressed && !r.compressed)
                    || (old.compressed == r.compressed && r.mtime_ms > old.mtime_ms)
            }
        };
        if replace {
            by_name.insert(name, r);
        }
    }
    let mut v: Vec<Rollout> = by_name.into_values().collect();
    v.sort_by(|a, b| {
        a.mtime_ms
            .cmp(&b.mtime_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_names() {
        let id = "01234567-89ab-7cde-8f01-23456789abcd";
        assert_eq!(
            thread_id_of(&format!("rollout-2026-01-02T03-04-05-{id}.jsonl")),
            Some(id)
        );
        assert_eq!(
            thread_id_of(&format!("rollout-2026-01-02T03-04-05-{id}_{id}.jsonl")),
            Some(id)
        );
        assert_eq!(thread_id_of("rollout-short.jsonl"), None);
    }
}
