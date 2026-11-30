//! An example adapter: each line of a plain-text journal file becomes a
//! record. Copy this file to start a new adapter.
//!
//! Settings: `{"file": "/path/to/journal.txt"}`. The cursor is the byte
//! offset after the last complete line and a hash of the bytes before it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use timneh_adapter_kit::lines::{self, Resume};
use timneh_adapter_kit::watch::Watch;
use timneh_adapter_kit::{
    Adapter, Collect, Error, Kind, KindSpec, Manifest, Needs, PROTOCOL, Record, Role, RunsOn,
    StartedBy, Suggests, Thread, Value, json,
};

struct Journal;

fn file_of(config: &Value) -> Result<PathBuf, String> {
    config
        .get("file")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| "set `file` to the journal file".to_string())
}

/// The thread key: the file's name, so a moved file keeps its thread.
fn thread_key(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "journal".into())
}

impl Adapter for Journal {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "example-journal".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Journal file".into(),
            reads: "Each line of one plain-text journal file.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                paths: vec!["the journal file".into()],
                ..Needs::default()
            },
            kinds: vec![KindSpec {
                kind: Kind::Message,
                durable: false,
                schema: None,
            }],
            suggests: Suggests {
                profile: Some("Daily".into()),
                ..Suggests::default()
            },
            config: json!({
                "type": "object",
                "properties": {"file": {"type": "string", "description": "The journal file"}},
                "required": ["file"],
                "additionalProperties": false
            }),
            backfill: true,
            follow: true,
            since: false,
        }
    }

    fn check(&self, config: &Value) -> Result<(), String> {
        let path = file_of(config)?;
        std::fs::File::open(&path)
            .map(|_| ())
            .map_err(|_| "the journal file cannot be opened".into())
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let path = file_of(&call.config).map_err(Error::config)?;
        let key = thread_key(&path);
        // The cursor is "<offset> <tail hash>", or nothing the first time.
        let (mut offset, mut tail) = match call.cursor.as_deref().and_then(|c| c.split_once(' ')) {
            Some((o, t)) => (
                o.parse::<u64>().map_err(|_| Error::cursor("bad offset"))?,
                t.to_string(),
            ),
            None => (0, String::new()),
        };
        let mut first = true;
        // The thread line: once in every call, before the thread's first
        // record, since the node this call uploads to may not hold it yet.
        let journal = || {
            let mut thread = Thread::new(&key, StartedBy::Person);
            thread.title = Some("Journal".into());
            thread
        };
        // Following: wake when the system says the file changed, and look at
        // least once a second in any case.
        let watch = call.follow.then(|| Watch::new(&[(path.clone(), false)]));
        loop {
            let mut reader = match lines::open_at(&path, offset, &tail) {
                Ok(Resume::Continue(r)) => r,
                // Shorter or rewritten: start again; keys repeat, nothing is lost.
                Ok(Resume::Restart) => {
                    offset = 0;
                    continue;
                }
                Err(_) => return Err(Error::source("the journal file cannot be read")),
            };
            // A new journal is written as a thread before its first line.
            if offset == 0 && !call.thread_written(&key) {
                call.thread(&journal())?;
            }
            let mut buf = Vec::new();
            let mut more = false;
            while !call.stopping() {
                if call.full() {
                    more = true;
                    break;
                }
                let Some(start) = reader
                    .next_line(&mut buf)
                    .map_err(|_| Error::source("read failed"))?
                else {
                    break;
                };
                let text = String::from_utf8_lossy(&buf).trim().to_string();
                if !text.is_empty() {
                    if !call.thread_written(&key) {
                        call.thread(&journal())?;
                    }
                    // The line's offset is its key: stable as the file only grows.
                    let record = Record::message(format!("{key}:{start}"), Role::Person, text)
                        .thread(&key)
                        .seq(start as i64);
                    call.record(record)?;
                }
            }
            let before = (offset, tail.clone());
            offset = reader.pos();
            tail = reader.tail();
            // Following, a cursor is written only when something changed.
            if first || before != (offset, tail.clone()) || more || call.stopping() {
                call.cursor(&format!("{offset} {tail}"), more)?;
            }
            first = false;
            let Some(watch) = &watch else { return Ok(()) };
            if call.stopping() || watch.wait(call, Duration::from_secs(1)).is_none() {
                return Ok(());
            }
        }
    }
}

fn main() {
    timneh_adapter_kit::run(Journal);
}
