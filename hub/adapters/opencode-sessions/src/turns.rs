//! Turns in opencode's newer tables, and the records they give.
//!
//! `session_message` holds one row per turn, with `type`, `seq` (its place
//! in the session) and `data` as JSON:
//!
//! - `user`: `text` and `time.created`: what the person said (in a child
//!   session, the agent that started it).
//! - `assistant`: `time.created`, `time.completed` once the reply is done,
//!   `error` when it failed, and `content`, a list of blocks in order: `text`
//!   blocks with `text` and no time, `reasoning` blocks, and `tool` blocks
//!   with `name`, `state.status` (`completed` or `error` once done),
//!   `state.metadata.exit` and `time.created`/`ran`/`completed`.
//! - `compaction`: `summary`, the text that replaced the history.
//! - `synthetic`, `system`, `idle` and changes of agent, model or place:
//!   opencode's own; left out.
//!
//! A block's record has the key `<turn id>:<block index>`; a user turn's or
//! a compaction's, `<turn id>:0`. A text block counts as finished once a
//! block follows it or the reply is done; its time is that of the latest
//! block with a time before it.

use timneh_adapter_kit::filecursor::COLD_MS;
use timneh_adapter_kit::sqlite::rusqlite::{self, Connection, OptionalExtension};
use timneh_adapter_kit::{Kind, Record, Role, Sensitivity, Since, json, time};

use crate::rows::{Session, flag, int, text};

pub struct Turn {
    pub id: String,
    pub session: String,
    pub kind: String,
    pub updated: i64,
    pub created: i64,
    pub completed: Option<i64>,
    pub failed: bool,
    /// A user turn's words, or a compaction's summary.
    pub text: Option<String>,
    pub blocks: Vec<Block>,
}

pub struct Block {
    pub index: usize,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub tool: Option<String>,
    pub status: Option<String>,
    pub created: Option<i64>,
    pub ran: Option<i64>,
    pub completed: Option<i64>,
    pub exit: Option<i64>,
}

/// The turn with this id, or `None` when it is gone.
pub fn turn(c: &Connection, id: &str) -> rusqlite::Result<Option<Turn>> {
    let found = c
        .query_row(
            "SELECT id, session_id, type, time_created, time_updated,
                    json_extract(d, '$.time.created'), json_extract(d, '$.time.completed'),
                    json_extract(d, '$.error') IS NOT NULL,
                    CASE type WHEN 'user' THEN json_extract(d, '$.text')
                              WHEN 'compaction' THEN json_extract(d, '$.summary') END
             FROM (SELECT id, session_id, type, time_created, time_updated,
                          CASE WHEN json_valid(data) THEN data ELSE '{}' END AS d
                   FROM session_message WHERE id = ?1)",
            [id],
            |r| {
                let row_created = int(r, 3)?.unwrap_or(0);
                Ok(Turn {
                    id: text(r, 0)?.unwrap_or_default(),
                    session: text(r, 1)?.unwrap_or_default(),
                    kind: text(r, 2)?.unwrap_or_default(),
                    updated: int(r, 4)?.unwrap_or(0),
                    created: int(r, 5)?.unwrap_or(row_created),
                    completed: int(r, 6)?,
                    failed: flag(r, 7)?,
                    text: text(r, 8)?,
                    blocks: Vec::new(),
                })
            },
        )
        .optional()?;
    let Some(mut t) = found else {
        return Ok(None);
    };
    if t.kind == "assistant" {
        let mut st = c.prepare(
            "SELECT b.key, json_extract(b.value, '$.type'),
                    CASE WHEN json_extract(b.value, '$.type') = 'text'
                         THEN json_extract(b.value, '$.text') END,
                    json_extract(b.value, '$.name'), json_extract(b.value, '$.state.status'),
                    json_extract(b.value, '$.time.created'), json_extract(b.value, '$.time.ran'),
                    json_extract(b.value, '$.time.completed'),
                    json_extract(b.value, '$.state.metadata.exit')
             FROM (SELECT CASE WHEN json_valid(data) THEN data ELSE '{}' END AS d
                   FROM session_message WHERE id = ?1) m,
                  json_each(m.d, '$.content') b
             WHERE json_type(m.d, '$.content') = 'array' AND b.type = 'object'
             ORDER BY b.key",
        )?;
        let rows = st.query_map([id], |r| {
            Ok(Block {
                index: int(r, 0)?.unwrap_or(0).max(0) as usize,
                kind: text(r, 1)?,
                text: text(r, 2)?,
                tool: text(r, 3)?,
                status: text(r, 4)?,
                created: int(r, 5)?,
                ran: int(r, 6)?,
                completed: int(r, 7)?,
                exit: int(r, 8)?,
            })
        })?;
        t.blocks = rows.collect::<rusqlite::Result<_>>()?;
    }
    Ok(Some(t))
}

/// The records of `turn` from block `from` on, each with its block index,
/// up to the first block not finished yet, whose index comes back with
/// them. `since` leaves out what began before it.
pub fn records(
    turn: &Turn,
    s: &Session,
    from: usize,
    since: Option<Since>,
    now: i64,
) -> (Vec<(usize, Record)>, Option<usize>) {
    let skipped = |at: i64| since.is_some_and(|s| at < s.ms());
    let key = |i: usize| format!("{}:{i}", turn.id);
    let mut out = Vec::new();
    match turn.kind.as_str() {
        "user" | "compaction" => {
            let Some(words) = turn.text.as_deref().filter(|w| !w.trim().is_empty()) else {
                return (out, None);
            };
            if from > 0 || skipped(turn.created) {
                return (out, None);
            }
            let (role, sensitivity) = match turn.kind.as_str() {
                "compaction" => (Role::System, Sensitivity::Sensitive),
                _ if s.parent.is_some() => (Role::Peer, Sensitivity::Normal),
                _ => (Role::Person, Sensitivity::Normal),
            };
            let r = Record::message(key(0), role, words)
                .thread(&s.id)
                .seq(turn.created)
                .occurred_at(time::rfc3339_ms(turn.created))
                .sensitivity(sensitivity);
            out.push((0, r));
            (out, None)
        }
        "assistant" => {
            // The reply is over: what is not finished will not be.
            let over = turn.completed.is_some() || turn.failed || turn.updated < now - COLD_MS;
            let mut last = turn.created;
            for (pos, b) in turn.blocks.iter().enumerate() {
                if let Some(t) = b.created {
                    last = last.max(t);
                }
                if b.index < from {
                    continue;
                }
                match b.kind.as_deref() {
                    Some("text") => {
                        let Some(words) = b.text.as_deref().filter(|w| !w.trim().is_empty()) else {
                            continue;
                        };
                        if !over && pos + 1 == turn.blocks.len() {
                            return (out, Some(b.index));
                        }
                        if skipped(last) {
                            continue;
                        }
                        let r = Record::message(key(b.index), Role::Agent, words)
                            .thread(&s.id)
                            .seq(last)
                            .occurred_at(time::rfc3339_ms(last))
                            .sensitivity(Sensitivity::Normal);
                        out.push((b.index, r));
                    }
                    Some("tool") => {
                        let outcome = match b.status.as_deref() {
                            Some("completed") => "ok",
                            Some("error") => "error",
                            _ if over => "no_result",
                            _ => return (out, Some(b.index)),
                        };
                        let start = b.ran.or(b.created).unwrap_or(last);
                        if skipped(start) {
                            continue;
                        }
                        let mut data = json!({
                            "tool": b.tool.as_deref().unwrap_or("unknown"),
                            "outcome": outcome
                        });
                        let end = b
                            .completed
                            .filter(|e| *e >= start && outcome != "no_result");
                        if let Some(end) = end {
                            data["duration_ms"] = json!(end - start);
                        }
                        if let Some(code) = b.exit {
                            data["exit_code"] = json!(code);
                        }
                        let mut r = Record::new(key(b.index), Kind::Activity)
                            .thread(&s.id)
                            .seq(b.created.unwrap_or(last))
                            .data(data)
                            .occurred_at(time::rfc3339_ms(start))
                            .sensitivity(Sensitivity::Normal);
                        if let Some(end) = end {
                            r = r.ends_at(time::rfc3339_ms(end));
                        }
                        out.push((b.index, r));
                    }
                    _ => {}
                }
            }
            (out, None)
        }
        _ => (out, None),
    }
}
