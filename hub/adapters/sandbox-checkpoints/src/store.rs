//! The private checkpoint directory. A writer lock orders concurrent saves.
//! Readers only see immutable, fully written files published by atomic rename.
use crate::directory::Directory;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use timneh_adapter_kit::{hash, serde_json, time};

pub const MAX_BYTES: usize = 96_000;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub title: Option<String>,
    pub project: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub note: Note,
    pub thread_title: String,
    pub occurred_at: String,
}

pub struct Entry {
    pub seq: i64,
    pub task: String,
    pub label: String,
    path: PathBuf,
}

pub fn identifier(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

fn state_home() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").filter(|p| !p.is_empty());
    #[cfg(windows)]
    let state = state.or_else(|| std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()));
    state
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| Path::new(&p).join(".local/state")))
}

pub fn folder(configured: Option<&str>) -> Result<PathBuf> {
    let dir = match configured {
        Some(path) => PathBuf::from(path),
        None => state_home()
            .ok_or("set an absolute checkpoint folder")?
            .join("timneh/sandbox-checkpoints"),
    };
    if !dir.is_absolute() {
        return Err("use an absolute checkpoint folder");
    }
    // A trailing slash or "/." makes lstat follow a final directory link.
    Ok(dir.components().collect())
}

fn private(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Reading the effective uid has no preconditions or side effects.
        meta.uid() == unsafe { libc::geteuid() }
            && meta.mode() & 0o077 == 0
            && if meta.is_dir() {
                meta.mode() & 0o700 == 0o700
            } else {
                meta.nlink() == 1
            }
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        true
    }
}

pub fn directory(dir: &Path) -> Result<Option<Directory>> {
    let guard = match Directory::enter(dir) {
        Ok(guard) => guard,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("use a private checkpoint directory owned by this user, not a link"),
    };
    if !fs::metadata(".").is_ok_and(|meta| meta.is_dir() && private(&meta)) {
        return Err("use a private checkpoint directory owned by this user (mode 0700)");
    }
    for name in [".journal", ".lock"] {
        match fs::symlink_metadata(name) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(meta) if meta.file_type().is_file() && private(&meta) => (),
            _ => return Err("use private regular checkpoint files, not links"),
        }
    }
    Ok(Some(guard))
}

// Only hold the shared lock while listing published files and reading their
// journal identifier. A slow output stream never holds up a writer.
pub fn snapshot(_directory: &Directory) -> Result<Option<(String, Vec<Entry>)>> {
    let dir = Path::new(".");
    let lock_path = Path::new(".lock");
    if !lock_path.exists() && !Path::new(".journal").exists() && entries(dir)?.is_empty() {
        return Ok(None);
    }
    let lock = read_file(lock_path)?;
    lock.lock_shared()
        .map_err(|_| "could not lock the checkpoint journal")?;
    let Some(id) = identity(dir)? else {
        return Ok(None);
    };
    Ok(Some((id, entries(dir)?)))
}

fn checked_open(path: &Path, mut options: OpenOptions) -> Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|_| "could not open a private checkpoint file")?;
    let meta = file
        .metadata()
        .map_err(|_| "could not inspect a checkpoint file")?;
    if !meta.is_file() || !private(&meta) {
        return Err("checkpoint files must be private regular files");
    }
    Ok(file)
}

fn read_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    checked_open(path, options)
}

fn random_id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "could not generate a local journal identifier")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn identity(dir: &Path) -> Result<Option<String>> {
    let path = dir.join(".journal");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if entries(dir)?.is_empty() {
                return Ok(None);
            }
            return Err("existing checkpoints have no journal identifier");
        }
        Ok(meta) if meta.file_type().is_file() && meta.len() == 32 => (),
        _ => return Err("invalid checkpoint journal identifier"),
    }
    let mut id = String::new();
    read_file(&path)?
        .take(33)
        .read_to_string(&mut id)
        .map_err(|_| "could not read the checkpoint journal identifier")?;
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(Some(id))
    } else {
        Err("invalid checkpoint journal identifier")
    }
}

fn private_file(path: &Path, create_new: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    if create_new {
        options.create_new(true);
    } else {
        options.create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    checked_open(path, options)
}

fn publish(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("invalid checkpoint path")?;
    let tmp = parent.join(format!(".pending-{}", random_id()?));
    let mut file = private_file(&tmp, true)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|_: std::io::Error| "could not persist the checkpoint")
}

fn entries(dir: &Path) -> Result<Vec<Entry>> {
    let files = fs::read_dir(dir).map_err(|_| "could not list the checkpoint journal")?;
    let mut result = Vec::new();
    for item in files {
        let item = item.map_err(|_| "could not list the checkpoint journal")?;
        let path = item.path();
        if path.extension() != Some(OsStr::new("json")) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(OsStr::to_str)
            .ok_or("invalid checkpoint filename")?;
        let mut parts = stem.split('+');
        let number = parts.next().unwrap_or_default();
        let task = parts.next().unwrap_or_default();
        let label = parts.next().unwrap_or_default();
        let seq = number
            .parse::<i64>()
            .map_err(|_| "invalid checkpoint sequence")?;
        if number.len() != 18
            || !number.bytes().all(|c| c.is_ascii_digit())
            || seq < 1
            || !identifier(task)
            || !label
                .strip_prefix("k-")
                .or_else(|| label.strip_prefix("h-"))
                .is_some_and(identifier)
            || parts.next().is_some()
            || !item
                .file_type()
                .map_err(|_| "could not check checkpoint file type")?
                .is_file()
        {
            return Err("unexpected file in the checkpoint journal");
        }
        result.push(Entry {
            seq,
            task: task.into(),
            label: label.into(),
            path,
        });
    }
    result.sort_unstable_by_key(|e| e.seq);
    if result.windows(2).any(|pair| pair[0].seq == pair[1].seq) {
        return Err("duplicate checkpoint sequence in the journal");
    }
    Ok(result)
}

impl Entry {
    pub fn read(&self) -> Result<Saved> {
        let file = read_file(&self.path)?;
        let mut data = Vec::new();
        file.take((MAX_BYTES * 7) as u64)
            .read_to_end(&mut data)
            .map_err(|_| "could not read the checkpoint")?;
        serde_json::from_slice(&data).map_err(|_| "invalid checkpoint data")
    }

    pub fn key(&self, journal: &str) -> String {
        format!("sandbox/{journal}/{}/{}", self.task, self.label)
    }
}

pub fn save(
    dir: &Path,
    task: Option<String>,
    checkpoint: Option<String>,
    note: Note,
) -> Result<(String, i64)> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(dir)
        .map_err(|_| "could not create the checkpoint folder")?;
    let guard = directory(dir)?.ok_or("the checkpoint folder disappeared")?;
    save_in(&guard, task, checkpoint, note)
}

fn save_in(
    _directory: &Directory,
    task: Option<String>,
    checkpoint: Option<String>,
    note: Note,
) -> Result<(String, i64)> {
    let dir = Path::new(".");
    let lock = private_file(&dir.join(".lock"), false)?;
    lock.lock()
        .map_err(|_| "could not lock the checkpoint journal")?;
    let journal = match identity(dir)? {
        Some(id) => id,
        None => {
            let id = random_id()?;
            publish(&dir.join(".journal"), id.as_bytes())?;
            id
        }
    };
    let task = task.unwrap_or_else(|| journal.clone());
    let label = match checkpoint {
        Some(c) => format!("k-{c}"),
        None => format!(
            "h-{}",
            hash::hex(&serde_json::to_vec(&note).map_err(|_| "invalid checkpoint data")?)
        ),
    };
    let found = entries(dir)?;
    if let Some(old) = found.iter().find(|e| e.task == task && e.label == label) {
        if old.read()?.note != note {
            return Err("this checkpoint key already identifies different content");
        }
        return Ok((old.key(&journal), old.seq));
    }
    let seq = found.last().map_or(1, |e| e.seq + 1);
    if seq > 999_999_999_999_999_999 {
        return Err("checkpoint journal is full");
    }
    let title = match (&note.title, found.iter().rev().find(|e| e.task == task)) {
        (Some(title), _) => title.clone(),
        (None, Some(last)) => last.read()?.thread_title,
        (None, None) => note
            .text
            .lines()
            .map(|l| {
                l.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(96)
                    .collect::<String>()
            })
            .find(|l| !l.trim().is_empty())
            .unwrap_or_else(|| "Sandbox checkpoint".into()),
    };
    let entry = Entry {
        seq,
        path: dir.join(format!("{seq:018}+{task}+{label}.json")),
        task,
        label,
    };
    let saved = Saved {
        note,
        thread_title: title,
        occurred_at: time::rfc3339_ms(time::now_ms()),
    };
    publish(
        &entry.path,
        &serde_json::to_vec(&saved).map_err(|_| "invalid checkpoint data")?,
    )?;
    Ok((entry.key(&journal), seq))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn opened_directory_owns_both_the_snapshot_and_the_next_save() {
        // Exercise process-wide cwd only in an isolated child test process.
        let var = "TIMNEH_CHECKPOINT_ROTATION_FIXTURE";
        let Some(root) = std::env::var_os(var) else {
            let root =
                std::env::temp_dir().join(format!("checkpoint-rotation-{}", random_id().unwrap()));
            fs::create_dir(&root).unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "store::tests::opened_directory_owns_both_the_snapshot_and_the_next_save",
                ])
                .env(var, &root)
                .current_dir(&root)
                .output()
                .unwrap();
            fs::remove_dir_all(root).unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stdout)
            );
            return;
        };
        let root = PathBuf::from(root);
        let current = root.join("current");
        let replacement = root.join("replacement");
        let archived = root.join("archived");
        let note = |text: &str| Note {
            text: text.into(),
            title: None,
            project: None,
        };
        for (name, path) in [("Original", &current), ("Replacement", &replacement)] {
            save(path, Some("task".into()), Some("first".into()), note(name)).unwrap();
        }
        let original = directory(&current).unwrap().unwrap();
        let (id, entries) = snapshot(&original).unwrap().unwrap();
        fs::rename(&current, &archived).unwrap();
        fs::rename(&replacement, &current).unwrap();
        assert_eq!(entries[0].read().unwrap().note.text, "Original");
        let (key, seq) = save_in(
            &original,
            Some("task".into()),
            Some("second".into()),
            note("Late save"),
        )
        .unwrap();
        assert_eq!(key, format!("sandbox/{id}/task/k-second"));
        assert_eq!(seq, 2);
        drop(original);
        let new = directory(&current).unwrap().unwrap();
        let (new_id, new_entries) = snapshot(&new).unwrap().unwrap();
        assert_ne!(id, new_id);
        assert_eq!(new_entries.len(), 1);
        assert_eq!(new_entries[0].read().unwrap().note.text, "Replacement");
        drop(new);
        let old = directory(&archived).unwrap().unwrap();
        assert_eq!(
            snapshot(&old).unwrap().unwrap().1[1]
                .read()
                .unwrap()
                .note
                .text,
            "Late save"
        );
    }
}
