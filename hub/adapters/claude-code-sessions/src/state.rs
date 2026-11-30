//! What the cursor keeps for a session file that may still grow, besides
//! its offset: tool calls waiting for their result, activities ready to be
//! written, the threads already written from the file, the depth of the
//! last lines (for `seq`), the rank and hash of the file's title and the
//! time of the last line read that had one.

use timneh_adapter_kit::{Value, hash, json};

/// How many recent lines keep their depth in the cursor.
const RECENT: usize = 16;
/// Most waiting tool calls kept per file; older ones are written without
/// an outcome.
pub const MAX_PENDING: usize = 64;

/// A tool call whose result has not been read yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub tool_use_id: String,
    pub key: String,
    pub thread: String,
    pub name: String,
    pub seq: i64,
    pub at: Option<String>,
}

/// An activity ready to be written.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub call: Pending,
    pub ends_at: Option<String>,
    pub outcome: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileExtra {
    /// Hashes of the thread keys written from this file.
    pub threads: Vec<String>,
    /// Rank and hash of the own thread's current title.
    pub title: Option<(u8, String)>,
    /// Hash of a line uuid and its depth, newest last.
    pub recent: Vec<(String, i64)>,
    pub pending: Vec<Pending>,
    pub ready: Vec<Ready>,
    /// The time of the last line read that had one.
    pub last_time: Option<String>,
}

fn opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

pub fn outcome_name(s: &str) -> &'static str {
    match s {
        "ok" => "ok",
        "error" => "error",
        _ => "no_result",
    }
}

impl FileExtra {
    pub fn uuid_hash(uuid: &str) -> String {
        hash::short(uuid.as_bytes())
    }

    pub fn note_depth(&mut self, uuid: &str, depth: i64) {
        self.recent.push((Self::uuid_hash(uuid), depth));
        if self.recent.len() > RECENT {
            self.recent.remove(0);
        }
    }

    pub fn depth_of(&self, uuid: &str) -> Option<i64> {
        let h = Self::uuid_hash(uuid);
        self.recent
            .iter()
            .rev()
            .find(|(u, _)| *u == h)
            .map(|(_, d)| *d)
    }

    pub fn last_depth(&self) -> i64 {
        self.recent.last().map(|(_, d)| *d).unwrap_or(-1)
    }

    pub fn has_thread(&self, key: &str) -> bool {
        self.threads.contains(&hash::short(key.as_bytes()))
    }

    pub fn add_thread(&mut self, key: &str) {
        let h = hash::short(key.as_bytes());
        if !self.threads.contains(&h) {
            self.threads.push(h);
        }
    }

    pub fn decode(v: &Value) -> Self {
        let mut e = FileExtra::default();
        if let Some(t) = v.get("t").and_then(Value::as_str)
            && t.len() % 8 == 0
            && t.is_ascii()
        {
            e.threads = (0..t.len())
                .step_by(8)
                .map(|i| t[i..i + 8].to_string())
                .collect();
        }
        if let Some(a) = v.get("n").and_then(Value::as_array)
            && let (Some(r), Some(h)) = (
                a.first().and_then(Value::as_u64),
                a.get(1).and_then(Value::as_str),
            )
        {
            e.title = Some((r as u8, h.to_string()));
        }
        e.last_time = v.get("l").and_then(Value::as_str).map(str::to_string);
        for d in v.get("d").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(u), Some(n)) = (
                d.get(0).and_then(Value::as_str),
                d.get(1).and_then(Value::as_i64),
            ) {
                e.recent.push((u.to_string(), n));
            }
        }
        let call = |a: &Value| -> Option<Pending> {
            Some(Pending {
                tool_use_id: opt(a.get(0)?)?,
                key: opt(a.get(1)?)?,
                thread: opt(a.get(2)?)?,
                name: opt(a.get(3)?)?,
                seq: a.get(4)?.as_i64()?,
                at: a.get(5).and_then(opt),
            })
        };
        for p in v.get("p").and_then(Value::as_array).into_iter().flatten() {
            if let Some(c) = call(p) {
                e.pending.push(c);
            }
        }
        for q in v.get("q").and_then(Value::as_array).into_iter().flatten() {
            if let Some(c) = call(q) {
                e.ready.push(Ready {
                    call: c,
                    ends_at: q.get(6).and_then(opt),
                    outcome: outcome_name(q.get(7).and_then(Value::as_str).unwrap_or("")),
                });
            }
        }
        e
    }

    pub fn encode(&self) -> Value {
        let mut o = serde_json::Map::new();
        let call = |c: &Pending| json!([c.tool_use_id, c.key, c.thread, c.name, c.seq, c.at]);
        if !self.threads.is_empty() {
            o.insert("t".into(), json!(self.threads.concat()));
        }
        if let Some((r, h)) = &self.title {
            o.insert("n".into(), json!([r, h]));
        }
        if let Some(l) = &self.last_time {
            o.insert("l".into(), json!(l));
        }
        if !self.recent.is_empty() {
            o.insert(
                "d".into(),
                json!(
                    self.recent
                        .iter()
                        .map(|(u, d)| json!([u, d]))
                        .collect::<Vec<_>>()
                ),
            );
        }
        if !self.pending.is_empty() {
            o.insert(
                "p".into(),
                json!(self.pending.iter().map(call).collect::<Vec<_>>()),
            );
        }
        if !self.ready.is_empty() {
            let q: Vec<Value> = self
                .ready
                .iter()
                .map(|r| {
                    let mut a = call(&r.call);
                    if let Value::Array(v) = &mut a {
                        v.push(json!(r.ends_at));
                        v.push(json!(r.outcome));
                    }
                    a
                })
                .collect();
            o.insert("q".into(), Value::Array(q));
        }
        Value::Object(o)
    }
}

use timneh_adapter_kit::serde_json;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut e = FileExtra::default();
        e.add_thread("s1");
        e.title = Some((3, "abcdefgh".into()));
        e.note_depth("u1", 4);
        e.last_time = Some("2026-01-01T00:00:01.000Z".into());
        let p = Pending {
            tool_use_id: "t1".into(),
            key: "u2".into(),
            thread: "s1".into(),
            name: "Read".into(),
            seq: 5,
            at: Some("2026-01-01T00:00:00.000Z".into()),
        };
        e.pending.push(p.clone());
        e.ready.push(Ready {
            call: p,
            ends_at: None,
            outcome: "error",
        });
        assert_eq!(FileExtra::decode(&e.encode()), e);
        assert_eq!(e.depth_of("u1"), Some(4));
        assert!(e.has_thread("s1"));
    }
}
