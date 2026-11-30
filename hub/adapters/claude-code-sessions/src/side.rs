//! Side chats: session files that replay the conversation they were
//! opened from.

use std::fs::File;

use timneh_adapter_kit::lines::Lines;
use timneh_adapter_kit::{Projects, StartedBy, Thread, Value, serde_json};

use crate::discover::{FileKind, SessionFile};
use crate::lines::when;

fn s<'v>(v: &'v Value, k: &str) -> Option<&'v str> {
    v.get(k).and_then(Value::as_str)
}

/// The own thread of `file` when it is a side chat's. Such a file replays
/// the conversation it was opened from: its messages carry that session's
/// id, and its own session holds only titles and harness lines, none of
/// which `kept` accepts. The thread is a child of the session it replays,
/// in the replayed lines' working folder, started when the side chat was
/// opened: at the first own line with a time, or else at the last time
/// before its first own line. `None` when the own session says anything
/// that is kept, or nothing is replayed.
pub fn thread(
    file: &SessionFile,
    projects: &Projects,
    kept: impl Fn(&Value) -> bool,
) -> Option<Thread> {
    if !matches!(file.kind, FileKind::Main) {
        return None;
    }
    let f = File::open(&file.path).ok()?;
    let mut lines = Lines::new(f, 0, Vec::new());
    let mut buf = Vec::new();
    let own = file.session.as_str();
    let mut parent: Option<String> = None;
    let mut base: Option<Value> = None;
    let mut last_time: Option<String> = None;
    // The last time before the first own line, once that line is read.
    let mut opened: Option<Option<String>> = None;
    let mut own_time: Option<String> = None;
    while let Ok(Some(_)) = lines.next_line(&mut buf) {
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        let at = when(&v);
        match s(&v, "sessionId") {
            Some(id) if id == own => {
                if kept(&v) {
                    return None;
                }
                if opened.is_none() {
                    opened = Some(last_time.clone());
                }
                if own_time.is_none() {
                    own_time = at.clone();
                }
            }
            Some(id) if matches!(s(&v, "type"), Some("user" | "assistant")) => {
                if parent.as_deref() != Some(id) {
                    parent = Some(id.to_string());
                    base = None;
                }
                if base.is_none() && s(&v, "cwd").is_some() {
                    base = Some(v.clone());
                }
            }
            _ => {}
        }
        if at.is_some() {
            last_time = at;
        }
    }
    let mut t = Thread::new(own, StartedBy::Person);
    t.parent = Some(parent?);
    if let Some(b) = &base {
        t.place = s(b, "cwd").map(str::to_string);
        t.project = t.place.as_deref().and_then(|p| projects.of_folder(p));
        t.client = Some(match s(b, "entrypoint") {
            Some(e) => format!("claude-code:{e}"),
            None => "claude-code".into(),
        });
    }
    t.started_at = own_time.or(opened.flatten()).or(last_time);
    Some(t)
}
