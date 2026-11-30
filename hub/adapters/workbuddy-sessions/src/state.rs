//! What the cursor keeps for a session file that may still grow, besides
//! its offset: tool calls waiting for their result, activities ready to be
//! written, the hash of the title last written, the time of the last line
//! read that had one, and where an agent's message was still being written.

use timneh_adapter_kit::{Value, json, serde_json};

/// Most waiting tool calls kept per file; older ones are written without
/// an outcome.
pub const MAX_PENDING: usize = 64;

/// A tool call whose result has not been read yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub call_id: String,
    pub key: String,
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

/// Most agent's messages still being written that one file remembers.
pub const MAX_DEFERRED: usize = 16;

/// The position of the first line of an agent's message that was still
/// being written, the file's modification time when it was read, and the
/// hashes of the ids of such messages.
#[derive(Debug, Clone, PartialEq)]
pub struct Deferred {
    pub offset: u64,
    pub tail: String,
    pub mtime_ms: i64,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileExtra {
    /// Hash of the generated title last written for the session.
    pub title: Option<String>,
    pub pending: Vec<Pending>,
    pub ready: Vec<Ready>,
    /// The time of the last line read that had one.
    pub last_time: Option<String>,
    pub deferred: Option<Deferred>,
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
    pub fn decode(v: &Value) -> Self {
        let mut e = FileExtra {
            title: v.get("n").and_then(opt),
            last_time: v.get("l").and_then(opt),
            ..FileExtra::default()
        };
        let call = |a: &Value| -> Option<Pending> {
            Some(Pending {
                call_id: opt(a.get(0)?)?,
                key: opt(a.get(1)?)?,
                name: opt(a.get(2)?)?,
                seq: a.get(3)?.as_i64()?,
                at: a.get(4).and_then(opt),
            })
        };
        for p in v.get("p").and_then(Value::as_array).into_iter().flatten() {
            e.pending.extend(call(p));
        }
        for q in v.get("q").and_then(Value::as_array).into_iter().flatten() {
            if let Some(c) = call(q) {
                e.ready.push(Ready {
                    call: c,
                    ends_at: q.get(5).and_then(opt),
                    outcome: outcome_name(q.get(6).and_then(Value::as_str).unwrap_or("")),
                });
            }
        }
        if let Some(w) = v.get("w").and_then(Value::as_array)
            && let (Some(offset), Some(tail), Some(mtime_ms)) = (
                w.first().and_then(Value::as_u64),
                w.get(1).and_then(opt),
                w.get(2).and_then(Value::as_i64),
            )
        {
            let ids = w
                .get(3)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(opt)
                .collect();
            e.deferred = Some(Deferred {
                offset,
                tail,
                mtime_ms,
                ids,
            });
        }
        e
    }

    pub fn encode(&self) -> Value {
        let call = |c: &Pending| json!([c.call_id, c.key, c.name, c.seq, c.at]);
        let mut o = serde_json::Map::new();
        if let Some(t) = &self.title {
            o.insert("n".into(), json!(t));
        }
        if let Some(l) = &self.last_time {
            o.insert("l".into(), json!(l));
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
        if let Some(d) = &self.deferred {
            o.insert("w".into(), json!([d.offset, d.tail, d.mtime_ms, d.ids]));
        }
        if o.is_empty() {
            Value::Null
        } else {
            Value::Object(o)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut e = FileExtra {
            title: Some("abcdefgh".into()),
            last_time: Some("2026-01-01T00:00:01.000Z".into()),
            ..FileExtra::default()
        };
        let p = Pending {
            call_id: "c1".into(),
            key: "s1:l1".into(),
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
        e.deferred = Some(Deferred {
            offset: 9,
            tail: "t".into(),
            mtime_ms: 3,
            ids: vec!["abcdefgh".into()],
        });
        assert_eq!(FileExtra::decode(&e.encode()), e);
        assert_eq!(FileExtra::default().encode(), Value::Null);
    }
}
