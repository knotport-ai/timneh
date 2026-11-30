//! Thread names, from `<folder>/session_index.jsonl`: one line per name
//! given, `{"id", "thread_name", "updated_at"}`; the newest line for an id
//! wins. The file is small, so each pass reads all of it for the current
//! names, and writes thread lines again only for names given after the
//! stored position (and, for a source that started with `since`, given at
//! or after that time).

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use timneh_adapter_kit::lines::{self, Lines, Resume};
use timneh_adapter_kit::{Collect, Error, Projects, Value, serde_json, since};

use crate::discover::Rollout;
use crate::rollout::{Settings, read_meta, thread_of};

pub const FILE: &str = "session_index.jsonl";

/// One name given: the thread, the name and when it was given.
fn entry(buf: &[u8]) -> Option<(String, String, Option<String>)> {
    let v: Value = serde_json::from_slice(buf).ok()?;
    let id = v.get("id")?.as_str()?.to_string();
    let name = v.get("thread_name")?.as_str()?.trim().to_string();
    let at = v
        .get("updated_at")
        .and_then(Value::as_str)
        .map(str::to_string);
    (!name.is_empty()).then_some((id, name, at))
}

/// The current name of every thread.
pub fn names(folder: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(f) = File::open(folder.join(FILE)) else {
        return out;
    };
    let mut l = Lines::new(f, 0, Vec::new());
    let mut buf = Vec::new();
    while let Ok(Some(_)) = l.next_line(&mut buf) {
        if let Some((id, name, _)) = entry(&buf) {
            out.insert(id, name);
        }
    }
    out
}

/// Writes the thread line again, with its new title, for each thread named
/// since `pos`. Returns the new position. A name is an update of the
/// thread, not a record of its own.
pub fn titles(
    folder: &Path,
    pos: (u64, String),
    rollouts: &HashMap<&str, &Rollout>,
    settings: &Settings,
    projects: &Projects,
    call: &mut Collect,
) -> Result<(u64, String), Error> {
    let path = folder.join(FILE);
    if !path.exists() {
        return Ok((0, String::new()));
    }
    let fail = |_| Error::source("the session index cannot be read");
    let mut l = match lines::open_at(&path, pos.0, &pos.1).map_err(fail)? {
        Resume::Continue(l) => l,
        Resume::Restart => match lines::open_at(&path, 0, "").map_err(fail)? {
            Resume::Continue(l) => l,
            Resume::Restart => return Err(Error::source("the session index cannot be read")),
        },
    };
    let mut buf = Vec::new();
    // The newest name of each thread named since `pos`, in the order named.
    let mut named: Vec<(String, String)> = Vec::new();
    while l.next_line(&mut buf).map_err(fail)?.is_some() {
        if let Some((id, name, at)) = entry(&buf) {
            named.retain(|(i, _)| *i != id);
            // A name given before `since` is left out like any item.
            if !since::skips(settings.since, at.as_deref()) {
                named.push((id, name));
            }
        }
    }
    for (id, name) in named {
        let Some(r) = rollouts.get(id.as_str()) else {
            continue;
        };
        let Some(meta) = read_meta(r) else { continue };
        if settings.includes(&meta) {
            call.thread(&thread_of(&meta, projects, Some(&name), None))?;
        }
    }
    Ok((l.pos(), l.tail()))
}
