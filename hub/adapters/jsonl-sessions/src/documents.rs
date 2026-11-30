//! Saved memory notes and tasks stored under the selected app folder.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use timneh_adapter_kit::filecursor::{FileKey, FileState};
use timneh_adapter_kit::{
    Collect, Error, Kind, Record, StartedBy, Thread, Value, hash, json, log, time,
};

use super::{Session, StorageKind};

const MAX_DOCUMENT_INPUT: u64 = 1024 * 1024;

fn roots(projects: &Path) -> (PathBuf, PathBuf) {
    (
        projects.with_file_name("memory"),
        projects.with_file_name("tasks"),
    )
}

fn directory(path: &Path) -> io::Result<Option<fs::ReadDir>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::read_dir(path).map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn watch_targets(projects: &Path) -> Vec<(PathBuf, bool)> {
    let (memory, tasks) = roots(projects);
    [(memory, false), (tasks, true)]
        .into_iter()
        .filter(|(path, _)| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()))
        .collect()
}

pub fn has_root(projects: &Path) -> bool {
    !watch_targets(projects).is_empty()
}

pub fn list(projects: &Path, sessions: &mut Vec<Session>) -> io::Result<()> {
    let (memory, tasks) = roots(projects);
    for entry in directory(&memory)?.into_iter().flatten() {
        add(projects, entry?, "md", StorageKind::Memory, sessions)?;
    }
    for bucket in directory(&tasks)?.into_iter().flatten() {
        let bucket = bucket?;
        if !bucket.file_type()?.is_dir() || bucket.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        for entry in directory(&bucket.path())?.into_iter().flatten() {
            add(projects, entry?, "json", StorageKind::Task, sessions)?;
        }
    }
    Ok(())
}

fn add(
    projects: &Path,
    entry: fs::DirEntry,
    extension: &str,
    kind: StorageKind,
    sessions: &mut Vec<Session>,
) -> io::Result<()> {
    let path = entry.path();
    if entry.file_name().to_string_lossy().starts_with('.')
        || path.extension().is_none_or(|ext| ext != extension)
        || !entry.file_type()?.is_file()
    {
        return Ok(());
    }
    let meta = entry.metadata()?;
    let modified = meta.modified()?;
    let created = meta.created().unwrap_or(modified);
    let nanos = modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_nanos()).ok())
        .unwrap_or_else(|| time::system_ms(modified));
    let relative = projects
        .parent()
        .and_then(|root| path.strip_prefix(root).ok())
        .expect("context path is under the app folder");
    sessions.push(Session {
        workspace: String::new(),
        key: FileKey::new(
            &relative.to_string_lossy(),
            time::system_ms(created),
            time::system_ms(modified),
        ),
        path,
        kind,
        stamp: Some((nanos, meta.len())),
    });
    Ok(())
}

struct Document {
    title: String,
    text: String,
    kind: &'static str,
    created: Option<i64>,
    updated: i64,
}

fn memory(text: String, file: &FileKey) -> Option<Document> {
    let text = text.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let title = text
        .lines()
        .find_map(|line| {
            let heading = line.trim_start().trim_start_matches('#');
            (heading != line.trim_start())
                .then_some(heading.trim())
                .filter(|heading| !heading.is_empty())
        })
        .unwrap_or("Saved memory note")
        .chars()
        .take(100)
        .collect();
    Some(Document {
        title,
        text,
        kind: "memory_note",
        created: Some(file.born_ms),
        updated: file.mtime_ms,
    })
}

fn task(text: &str, file: &FileKey) -> Option<Document> {
    let value: Value = timneh_adapter_kit::serde_json::from_str(text).ok()?;
    let title = value["subject"].as_str()?.trim();
    let status = value["status"].as_str()?.trim();
    if title.is_empty() || status.is_empty() || value["id"].as_str()?.trim().is_empty() {
        return None;
    }
    let mut text = format!("{title}\n\nStatus: {status}");
    for field in ["description", "activeForm"] {
        if let Some(value) = value[field]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != title)
        {
            text.push_str("\n\n");
            text.push_str(value);
        }
    }
    Some(Document {
        title: title.chars().take(100).collect(),
        text,
        kind: "task",
        created: valid_ms(value["createdAt"].as_i64()),
        updated: valid_ms(value["updatedAt"].as_i64()).unwrap_or(file.mtime_ms),
    })
}

fn valid_ms(value: Option<i64>) -> Option<i64> {
    value.filter(|ms| (0..=253_402_300_799_999).contains(ms))
}

pub fn read(call: &mut Collect, session: &Session, state: FileState) -> Result<FileState, Error> {
    let key = &session.key;
    let stamp = json!(session.stamp);
    if state.complete && state.extra["stamp"] == stamp {
        return Ok(state);
    }
    let source_error = |_| Error::source("could not read saved app context");
    let file = File::open(&session.path).map_err(source_error)?;
    let mut bytes = Vec::new();
    file.take(MAX_DOCUMENT_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(source_error)?;
    let oversized = bytes.len() as u64 > MAX_DOCUMENT_INPUT;
    let doc = match session.kind {
        StorageKind::Memory => bounded_utf8(bytes, oversized).and_then(|text| memory(text, key)),
        StorageKind::Task if !oversized => {
            bounded_utf8(bytes, false).and_then(|text| task(&text, key))
        }
        StorageKind::Task => {
            log("skipped a saved task larger than 1 MiB");
            None
        }
        StorageKind::Transcript => unreachable!("transcripts are read separately"),
    };
    if let Some(doc) = doc {
        let thread_key = format!("document:{}", key.id);
        let revision = hash::hex(doc.text.as_bytes());
        let record_key = format!("{thread_key}:{revision}");
        if state.extra["revision"].as_str() != Some(&revision) {
            let mut thread = Thread::new(&thread_key, StartedBy::System);
            thread.title = Some(doc.title);
            thread.started_at = doc.created.map(time::rfc3339_ms);
            if !call.thread_written(&thread_key) {
                call.thread(&thread)?;
            }
            let mut record = Record::new(record_key, Kind::Document)
                .thread(thread_key)
                .seq(doc.updated)
                .occurred_at(time::rfc3339_ms(doc.updated))
                .text(doc.text)
                .data(json!({"type": doc.kind}));
            if oversized {
                record.truncated = Some(true);
            }
            call.record(record)?;
        }
        return Ok(FileState {
            complete: true,
            extra: json!({"stamp": stamp, "revision": revision}),
            ..FileState::start()
        });
    }
    let mut state = state;
    if !state.extra.is_object() {
        state.extra = json!({});
    }
    state.extra["stamp"] = stamp;
    state.complete = true;
    Ok(state)
}

fn bounded_utf8(bytes: Vec<u8>, may_have_cut_codepoint: bool) -> Option<String> {
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(error) if may_have_cut_codepoint && error.utf8_error().error_len().is_none() => {
            let end = error.utf8_error().valid_up_to();
            let mut bytes = error.into_bytes();
            bytes.truncate(end);
            String::from_utf8(bytes).ok()
        }
        Err(_) => None,
    }
}
