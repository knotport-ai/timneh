//! The cursor: which conversations were read as they are now, how far into
//! each recent conversation the records go, and the time a source that
//! began with `since` started from.
//!
//! `{"v": 1, "w": <conversations>, "c": {"<id hash>": [step, "<hash>", ms]}, "t": <ms>}`
//!
//! For a conversation, the step is the last one written and the hash covers
//! every step up to it. A conversation that changes is read again: only its
//! later steps are written while the hash still matches; when an earlier
//! step changed (a reverted turn, say), all its steps are written again,
//! under the same keys.

use std::collections::HashMap;

use timneh_adapter_kit::sqlite::Watermark;
use timneh_adapter_kit::{Since, Value, hash, json, serde_json};

use crate::steps::{Step, Who};

const VERSION: u64 = 1;

/// How long before the latest change read a conversation is still looked
/// for: a change that commits late is read on the next run.
pub const MARGIN_MS: i64 = 60_000;

/// Most conversations whose progress is kept, the most recently changed.
/// An older one that changes again is written again from its start.
pub const MAX_PROGRESS: usize = 1500;

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub last: i64,
    pub chain: String,
    pub modified: i64,
}

pub struct Cursor {
    pub conversations: Watermark,
    progress: HashMap<String, Progress>,
    pub since: Option<Since>,
}

/// The hash of the steps numbered up to `last`.
pub fn chain(steps: &[Step], last: i64) -> String {
    let mut b = Vec::new();
    for s in steps.iter().take_while(|s| s.index <= last) {
        let who = if s.who == Who::Person { 'p' } else { 'a' };
        b.extend_from_slice(format!("{}:{who}:{}:", s.index, s.text.len()).as_bytes());
        b.extend_from_slice(s.text.as_bytes());
    }
    hash::short(&b)
}

fn key(id: &str) -> String {
    hash::short(id.as_bytes())
}

impl Cursor {
    pub fn decode(text: Option<&str>) -> Result<Cursor, String> {
        let mut c = Cursor {
            conversations: Watermark::new(MARGIN_MS),
            progress: HashMap::new(),
            since: None,
        };
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return Ok(c);
        };
        let v: Value =
            serde_json::from_str(text).map_err(|_| "the cursor is not JSON".to_string())?;
        if v.get("v").and_then(Value::as_u64) != Some(VERSION) {
            return Err("the cursor has an unknown version".into());
        }
        c.conversations = Watermark::decode(v.get("w"), MARGIN_MS)?;
        let damaged = || "a conversation's progress in the cursor is damaged".to_string();
        for (k, p) in v.get("c").and_then(Value::as_object).into_iter().flatten() {
            let p = (|| {
                Some(Progress {
                    last: p.get(0)?.as_i64()?,
                    chain: p.get(1)?.as_str()?.to_string(),
                    modified: p.get(2)?.as_i64()?,
                })
            })()
            .ok_or_else(damaged)?;
            c.progress.insert(k.clone(), p);
        }
        c.since = match v.get("t") {
            None | Some(Value::Null) => None,
            Some(t) => Some(Since::from_ms(
                t.as_i64().ok_or("the cursor's start time is damaged")?,
            )),
        };
        Ok(c)
    }

    /// Takes the `since` of a fresh call unless the cursor holds one, and
    /// returns the one that applies.
    pub fn start(&mut self, call_since: Option<Since>) -> Option<Since> {
        if self.since.is_none()
            && let Some(s) = call_since
        {
            self.since = Some(s);
            self.conversations.start_at(s.ms());
        }
        self.since
    }

    /// The step after which `steps` of conversation `id` are new: the last
    /// one written, while the steps up to it are unchanged.
    pub fn written_up_to(&self, id: &str, steps: &[Step]) -> Option<i64> {
        let p = self.progress.get(&key(id))?;
        (chain(steps, p.last) == p.chain).then_some(p.last)
    }

    /// True when the cursor knows conversation `id`.
    pub fn knows(&self, id: &str) -> bool {
        self.progress.contains_key(&key(id))
    }

    /// Records that the steps of `id` up to `last` were written.
    pub fn wrote(&mut self, id: &str, steps: &[Step], last: i64, modified: i64) {
        self.progress.insert(
            key(id),
            Progress {
                last,
                chain: chain(steps, last),
                modified,
            },
        );
    }

    pub fn encode(&mut self) -> String {
        if self.progress.len() > MAX_PROGRESS {
            let mut by_age: Vec<(i64, String)> = self
                .progress
                .iter()
                .map(|(k, p)| (p.modified, k.clone()))
                .collect();
            by_age.sort();
            let drop = by_age.len() - MAX_PROGRESS;
            for (_, k) in by_age.into_iter().take(drop) {
                self.progress.remove(&k);
            }
        }
        let mut c = serde_json::Map::new();
        for (k, p) in &self.progress {
            c.insert(k.clone(), json!([p.last, p.chain, p.modified]));
        }
        let mut v = json!({"v": VERSION, "w": self.conversations.encode()});
        if !c.is_empty() {
            v["c"] = Value::Object(c);
        }
        if let Some(s) = self.since {
            v["t"] = json!(s.ms());
        }
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(index: i64, text: &str) -> Step {
        Step {
            index,
            who: Who::Agent,
            text: text.into(),
        }
    }

    #[test]
    fn progress_follows_the_steps() {
        let steps = vec![step(0, "a"), step(2, "b")];
        let mut c = Cursor::decode(None).unwrap();
        assert_eq!(c.written_up_to("x", &steps), None);
        c.wrote("x", &steps, 2, 10);
        c.conversations.note("x", 10);
        c.start(Some(Since::from_ms(5)));
        let mut d = Cursor::decode(Some(&c.encode())).unwrap();
        // A step after the last one written leaves the progress valid.
        let more = vec![step(0, "a"), step(2, "b"), step(3, "c")];
        assert_eq!(d.written_up_to("x", &more), Some(2));
        // A changed step before it does not.
        let changed = vec![step(0, "a"), step(2, "B"), step(3, "c")];
        assert_eq!(d.written_up_to("x", &changed), None);
        assert_eq!(d.since, Some(Since::from_ms(5)));
        assert!(!d.conversations.wants("x", 10));
        for i in 0..MAX_PROGRESS + 3 {
            d.wrote(&format!("c{i}"), &steps, 2, i as i64);
        }
        let e = Cursor::decode(Some(&d.encode())).unwrap();
        assert_eq!(e.progress.len(), MAX_PROGRESS);
        assert!(!e.knows("c0") && e.knows(&format!("c{}", MAX_PROGRESS + 2)));
        assert!(Cursor::decode(Some(r#"{"v":1,"c":{"k":[1]}}"#)).is_err());
        assert!(Cursor::decode(Some(r#"{"v":2}"#)).is_err());
    }
}
