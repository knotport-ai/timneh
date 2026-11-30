//! The cursor: where reading each table got to, the parts and turns still
//! being written, and the time a source that began with `since` started
//! from.
//!
//! ```text
//! {"v": 1,
//!  "p": <parts>, "s": <sessions>,          the older tables
//!  "m": <turns>, "w": <newer sessions>,    the newer tables
//!  "q": [<part id>, ...], "r": [[<turn id>, <next block>], ...],
//!  "t": <ms>}
//! ```
//!
//! A cursor written before the newer tables were read has no `m`, `w` or
//! `r`: those start empty, so the next run reads the newer tables from the
//! start and the older ones from where they were.

use timneh_adapter_kit::sqlite::Watermark;
use timneh_adapter_kit::{Since, Value, json, serde_json};

const VERSION: u64 = 1;

/// How long before the latest change read a row is still looked for: a
/// transaction that commits after a later one is read on the next run.
pub const MARGIN_MS: i64 = 60_000;

/// Most parts, and most turns, kept waiting for their end; the oldest are
/// let go.
pub const MAX_PENDING: usize = 64;

pub struct Cursor {
    pub parts: Watermark,
    pub sessions: Watermark,
    pub turns: Watermark,
    pub new_sessions: Watermark,
    /// Parts read before they were finished, oldest first.
    pub pending: Vec<String>,
    /// Turns read before they were finished, with the block to go on from.
    pub waiting: Vec<(String, usize)>,
    pub since: Option<Since>,
}

impl Cursor {
    pub fn decode(text: Option<&str>) -> Result<Cursor, String> {
        let mut c = Cursor {
            parts: Watermark::new(MARGIN_MS),
            sessions: Watermark::new(MARGIN_MS),
            turns: Watermark::new(MARGIN_MS),
            new_sessions: Watermark::new(MARGIN_MS),
            pending: Vec::new(),
            waiting: Vec::new(),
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
        c.parts = Watermark::decode(v.get("p"), MARGIN_MS)?;
        c.sessions = Watermark::decode(v.get("s"), MARGIN_MS)?;
        c.turns = Watermark::decode(v.get("m"), MARGIN_MS)?;
        c.new_sessions = Watermark::decode(v.get("w"), MARGIN_MS)?;
        for id in v.get("q").and_then(Value::as_array).into_iter().flatten() {
            let id = id
                .as_str()
                .ok_or("a waiting part in the cursor is damaged")?;
            c.pending.push(id.to_string());
        }
        for w in v.get("r").and_then(Value::as_array).into_iter().flatten() {
            let id = w.get(0).and_then(Value::as_str);
            let next = w.get(1).and_then(Value::as_u64);
            let (Some(id), Some(next)) = (id, next) else {
                return Err("a waiting turn in the cursor is damaged".into());
            };
            c.waiting.push((id.to_string(), next as usize));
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
            for w in [
                &mut self.parts,
                &mut self.sessions,
                &mut self.turns,
                &mut self.new_sessions,
            ] {
                w.start_at(s.ms());
            }
        }
        self.since
    }

    /// Keeps part `id` waiting, once.
    pub fn wait(&mut self, id: &str) -> bool {
        if self.pending.iter().any(|p| p == id) {
            return false;
        }
        self.pending.push(id.to_string());
        if self.pending.len() > MAX_PENDING {
            self.pending.remove(0);
        }
        true
    }

    pub fn done(&mut self, id: &str) {
        self.pending.retain(|p| p != id);
    }

    /// The block turn `id` goes on from, when it waits.
    pub fn waiting_at(&self, id: &str) -> Option<usize> {
        self.waiting.iter().find(|(w, _)| w == id).map(|(_, n)| *n)
    }

    /// Keeps turn `id` waiting at block `next`.
    pub fn turn_wait(&mut self, id: &str, next: usize) {
        match self.waiting.iter_mut().find(|(w, _)| w == id) {
            Some(w) => w.1 = next,
            None => {
                self.waiting.push((id.to_string(), next));
                if self.waiting.len() > MAX_PENDING {
                    self.waiting.remove(0);
                }
            }
        }
    }

    pub fn turn_done(&mut self, id: &str) {
        self.waiting.retain(|(w, _)| w != id);
    }

    pub fn encode(&mut self) -> String {
        let mut v = json!({
            "v": VERSION,
            "p": self.parts.encode(),
            "s": self.sessions.encode(),
            "m": self.turns.encode(),
            "w": self.new_sessions.encode(),
        });
        if !self.pending.is_empty() {
            v["q"] = json!(self.pending);
        }
        if !self.waiting.is_empty() {
            v["r"] = json!(self.waiting);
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

    #[test]
    fn round_trip_and_damage() {
        let mut c = Cursor::decode(None).unwrap();
        c.parts.note("prt_1", 5);
        c.turns.note("msg_1", 7);
        assert!(c.wait("prt_2") && !c.wait("prt_2"));
        c.turn_wait("msg_2", 1);
        c.turn_wait("msg_2", 3);
        c.start(Some(Since::from_ms(3)));
        let text = c.encode();
        let mut d = Cursor::decode(Some(&text)).unwrap();
        assert_eq!(d.pending, vec!["prt_2".to_string()]);
        assert_eq!(d.waiting_at("msg_2"), Some(3));
        assert_eq!(d.since, Some(Since::from_ms(3)));
        assert!(!d.parts.wants("prt_1", 5) && d.parts.wants("prt_1", 6));
        assert!(!d.turns.wants("msg_1", 7));
        // A later call's `since` does not replace the cursor's.
        assert_eq!(d.start(Some(Since::from_ms(9))), Some(Since::from_ms(3)));
        for i in 0..MAX_PENDING + 5 {
            d.wait(&format!("x{i}"));
            d.turn_wait(&format!("y{i}"), 0);
        }
        assert_eq!(
            (d.pending.len(), d.waiting.len()),
            (MAX_PENDING, MAX_PENDING)
        );
        assert_eq!(d.waiting_at("y68"), Some(0));
        d.turn_done("y68");
        assert!(d.waiting_at("y68").is_none());
        assert!(Cursor::decode(Some("nope")).is_err());
        assert!(Cursor::decode(Some(r#"{"v":7}"#)).is_err());
        assert!(Cursor::decode(Some(r#"{"v":1,"q":[1]}"#)).is_err());
        assert!(Cursor::decode(Some(r#"{"v":1,"r":[["a"]]}"#)).is_err());
    }

    #[test]
    fn a_cursor_from_before_the_newer_tables_is_read() {
        let old = r#"{"v":1,"p":{"a":1000000,"s":[[0,"AAAAAAAA"]]},"s":{"a":50},"q":["prt_9"]}"#;
        let c = Cursor::decode(Some(old)).unwrap();
        assert!(
            !c.parts.wants("x", 10),
            "the older tables go on from where they were"
        );
        assert!(
            c.turns.wants("x", 0),
            "the newer tables are read from the start"
        );
        assert_eq!(c.pending, vec!["prt_9".to_string()]);
        assert!(c.waiting.is_empty());
    }
}
