//! Thread names, from `<folder>/session_index.jsonl`: one line per name
//! given, `{"id", "thread_name", "updated_at"}`; the newest line for an id
//! wins. The file is small, so each pass reads all of it for the current
//! names, and writes thread lines again only for names given after the
//! stored position (and, for a source that started with `since`, given at
//! or after that time), each with an event that marks the title as the
//! thread's name: a node shows such a title without reading the thread.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use timneh_adapter_kit::lines::{self, Lines, Resume};
use timneh_adapter_kit::{
    Collect, Error, Kind, Projects, Record, Sensitivity, Value, hash, json, serde_json, since, time,
};

use crate::discover::Rollout;
use crate::rollout::{Settings, read_meta, thread_of};

pub const FILE: &str = "session_index.jsonl";

/// One name given: the thread, the name and when it was given.
type Entry = (String, String, Option<String>);

fn entry(buf: &[u8]) -> Option<Entry> {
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

/// The event that marks `name`, given at `at`, as the title of thread
/// `id`: its key ends in the short hash of the name, as a node checks.
/// `seq` 0 comes before every line of a rollout.
pub fn name_event(id: &str, name: &str, at: Option<&str>) -> Record {
    let h = hash::short(name.as_bytes());
    let mut rec = Record::new(format!("{id}:title:{h}"), Kind::Event)
        .thread(id)
        .seq(0)
        .text(name)
        .data(json!({"title": "name"}))
        .sensitivity(Sensitivity::Normal);
    rec.occurred_at = at.and_then(time::normalize);
    rec
}

/// Writes the thread line again, with its new title, and its name event,
/// for each thread named since `pos` whose rollout `find` finds. Returns
/// the new position and whether it stopped early, before the line of the
/// first name not written.
pub fn titles(
    folder: &Path,
    pos: (u64, String),
    find: &mut dyn FnMut(&str) -> Option<Rollout>,
    settings: &Settings,
    projects: &Projects,
    call: &mut Collect,
) -> Result<((u64, String), bool), Error> {
    let path = folder.join(FILE);
    if !path.exists() {
        return Ok(((0, String::new()), false));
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
    // The newest name of each thread named since `pos`, in the order named,
    // with the position before its line.
    let mut named: Vec<((u64, String), Entry)> = Vec::new();
    let mut before = (l.pos(), l.tail());
    while l.next_line(&mut buf).map_err(fail)?.is_some() {
        if let Some((id, name, at)) = entry(&buf) {
            named.retain(|(_, (i, _, _))| *i != id);
            // A name given before `since` is left out like any item.
            if !since::skips(settings.since, at.as_deref()) {
                named.push((before, (id, name, at)));
            }
        }
        before = (l.pos(), l.tail());
    }
    for (start, (id, name, at)) in named {
        let Some(r) = find(&id) else { continue };
        let Some(meta) = read_meta(&r) else { continue };
        if !settings.includes(&meta) {
            continue;
        }
        if call.stopping() || call.full() {
            return Ok((start, true));
        }
        call.thread(&thread_of(&meta, projects, Some(&name), None))?;
        call.record(name_event(&id, &name, at.as_deref()))?;
    }
    Ok(((l.pos(), l.tail()), false))
}
