//! The rows read from opencode's database, and the queries that read them.
//!
//! opencode keeps sessions in one of two sets of tables, or in both. The
//! older set:
//!
//! - `session`: one row per session; `parent_id` names the session that
//!   started it, `directory` its working directory.
//! - `message`: one row per turn; `data` is JSON whose `role` is `user` or
//!   `assistant`, with `time.created` and, once a reply is finished,
//!   `time.completed`. A compaction's summary is a reply with `summary`.
//! - `part`: the pieces of a turn; `data` is JSON whose `type` is `text`,
//!   `tool`, `reasoning`, `patch`, `file`, `step-start`, `step-finish` or
//!   `compaction`. A `text` part has `text`, `synthetic` when opencode wrote
//!   it, and `time.start`/`time.end`; a `tool` part has `tool` and `state`
//!   with `status` (`pending`, `running`, `completed` or `error`) and
//!   `time.start`/`time.end`.
//!
//! The newer set, read in [`crate::turns`]: `session_v2`, with the same
//! columns as `session`, and `session_message`, one row per turn.
//!
//! Every row has `time_created` and `time_updated` in Unix milliseconds;
//! a row's `time_updated` changes each time opencode writes it. Values are
//! taken out of the JSON by the database, so a large tool output is never
//! loaded.

use timneh_adapter_kit::sqlite::rusqlite::types::ValueRef;
use timneh_adapter_kit::sqlite::rusqlite::{self, Connection, OptionalExtension, Row};

/// Which sets of tables the database has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tables {
    /// `session`, `message` and `part`.
    pub old: bool,
    /// `session_v2` and `session_message`.
    pub new: bool,
}

/// A session table: `session` or `session_v2`.
pub const OLD_SESSIONS: &str = "session";
pub const NEW_SESSIONS: &str = "session_v2";

pub struct Session {
    pub id: String,
    pub parent: Option<String>,
    pub directory: String,
    pub title: String,
    pub created: i64,
}

pub struct Message {
    pub role: Option<String>,
    pub created: Option<i64>,
    pub completed: Option<i64>,
    /// The reply ended in an error.
    pub failed: bool,
    /// A compaction's summary.
    pub summary: bool,
}

pub struct Part {
    pub id: String,
    pub message: String,
    pub session: String,
    pub created: i64,
    pub updated: i64,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub synthetic: bool,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub tool: Option<String>,
    pub status: Option<String>,
    pub tool_start: Option<i64>,
    pub tool_end: Option<i64>,
    pub exit: Option<i64>,
}

pub fn text(r: &Row, i: usize) -> rusqlite::Result<Option<String>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Text(b) | ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Integer(n) => Some(n.to_string()),
        _ => None,
    })
}

pub fn int(r: &Row, i: usize) -> rusqlite::Result<Option<i64>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => Some(n),
        ValueRef::Real(f) if f.is_finite() => Some(f as i64),
        _ => None,
    })
}

pub fn flag(r: &Row, i: usize) -> rusqlite::Result<bool> {
    Ok(int(r, i)?.is_some_and(|n| n != 0))
}

fn exists(c: &Connection, table: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |r| r.get(0),
    )
}

pub fn tables(c: &Connection) -> rusqlite::Result<Tables> {
    Ok(Tables {
        old: exists(c, "session")? && exists(c, "message")? && exists(c, "part")?,
        new: exists(c, "session_v2")? && exists(c, "session_message")?,
    })
}

/// Errors when neither set of tables is there with the columns this
/// adapter reads.
pub fn check(c: &Connection) -> rusqlite::Result<()> {
    let t = tables(c)?;
    let old = [
        "SELECT id, parent_id, directory, title, time_created, time_updated FROM session LIMIT 0",
        "SELECT id, session_id, time_created, time_updated, data FROM message LIMIT 0",
        "SELECT id, message_id, session_id, time_created, time_updated, data FROM part LIMIT 0",
    ];
    let new = [
        "SELECT id, parent_id, directory, title, time_created, time_updated FROM session_v2 LIMIT 0",
        "SELECT id, session_id, type, time_created, time_updated, data FROM session_message LIMIT 0",
    ];
    let mut sql: Vec<&str> = Vec::new();
    if t.old || !t.new {
        sql.extend(old);
    }
    if t.new {
        sql.extend(new);
    }
    for s in sql {
        c.prepare(s)?;
    }
    Ok(())
}

/// The id and change time of every row of `table` changed at or after
/// `floor`, in the order they changed.
pub fn changed(
    c: &Connection,
    table: &str,
    floor: Option<i64>,
) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut st = c.prepare(&format!(
        "SELECT id, time_updated FROM {table} WHERE time_updated >= ?1 ORDER BY time_updated, id"
    ))?;
    let rows = st.query_map([floor.unwrap_or(i64::MIN)], |r| {
        Ok((text(r, 0)?.unwrap_or_default(), int(r, 1)?.unwrap_or(0)))
    })?;
    rows.collect()
}

/// The parts with these ids, in the same order; a part that is gone is
/// left out.
pub fn parts(c: &Connection, ids: &[String]) -> rusqlite::Result<Vec<Part>> {
    let mut st = c.prepare(
        "SELECT id, message_id, session_id, time_created, time_updated,
                json_extract(d, '$.type'),
                CASE WHEN json_extract(d, '$.type') = 'text' THEN json_extract(d, '$.text') END,
                json_extract(d, '$.synthetic') OR json_extract(d, '$.ignored'),
                json_extract(d, '$.time.start'), json_extract(d, '$.time.end'),
                json_extract(d, '$.tool'), json_extract(d, '$.state.status'),
                json_extract(d, '$.state.time.start'), json_extract(d, '$.state.time.end'),
                json_extract(d, '$.state.metadata.exit')
         FROM (SELECT id, message_id, session_id, time_created, time_updated,
                      CASE WHEN json_valid(data) THEN data ELSE '{}' END AS d
               FROM part WHERE id = ?1)",
    )?;
    let mut out = Vec::new();
    for id in ids {
        let part = st
            .query_row([id], |r| {
                Ok(Part {
                    id: text(r, 0)?.unwrap_or_default(),
                    message: text(r, 1)?.unwrap_or_default(),
                    session: text(r, 2)?.unwrap_or_default(),
                    created: int(r, 3)?.unwrap_or(0),
                    updated: int(r, 4)?.unwrap_or(0),
                    kind: text(r, 5)?,
                    text: text(r, 6)?,
                    synthetic: flag(r, 7)?,
                    start: int(r, 8)?,
                    end: int(r, 9)?,
                    tool: text(r, 10)?,
                    status: text(r, 11)?,
                    tool_start: int(r, 12)?,
                    tool_end: int(r, 13)?,
                    exit: int(r, 14)?,
                })
            })
            .optional()?;
        out.extend(part);
    }
    Ok(out)
}

pub fn message(c: &Connection, id: &str) -> rusqlite::Result<Option<Message>> {
    c.query_row(
        "SELECT json_extract(d, '$.role'), json_extract(d, '$.time.created'),
                json_extract(d, '$.time.completed'), json_extract(d, '$.error') IS NOT NULL,
                json_extract(d, '$.summary')
         FROM (SELECT CASE WHEN json_valid(data) THEN data ELSE '{}' END AS d
               FROM message WHERE id = ?1)",
        [id],
        |r| {
            Ok(Message {
                role: text(r, 0)?,
                created: int(r, 1)?,
                completed: int(r, 2)?,
                failed: flag(r, 3)?,
                summary: flag(r, 4)?,
            })
        },
    )
    .optional()
}

/// True when the older `message` table has a row with this id.
pub fn in_message(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM message WHERE id = ?1)",
        [id],
        |r| r.get(0),
    )
}

/// A session from `table` (see [`OLD_SESSIONS`] and [`NEW_SESSIONS`]).
pub fn session(c: &Connection, table: &str, id: &str) -> rusqlite::Result<Option<Session>> {
    c.query_row(
        &format!("SELECT id, parent_id, directory, title, time_created FROM {table} WHERE id = ?1"),
        [id],
        |r| {
            Ok(Session {
                id: text(r, 0)?.unwrap_or_default(),
                parent: text(r, 1)?.filter(|p| !p.is_empty()),
                directory: text(r, 2)?.unwrap_or_default(),
                title: text(r, 3)?.unwrap_or_default(),
                created: int(r, 4)?.unwrap_or(0),
            })
        },
    )
    .optional()
}

/// True when the session has a turn, in the table set that `table`
/// belongs to, that began at or after `since`.
pub fn has_turns(
    c: &Connection,
    table: &str,
    session: &str,
    since: Option<i64>,
) -> rusqlite::Result<bool> {
    let sql = if table == NEW_SESSIONS {
        "SELECT EXISTS (SELECT 1 FROM session_message WHERE session_id = ?1 AND time_created >= ?2
                        AND type IN ('user', 'assistant', 'compaction'))"
    } else {
        "SELECT EXISTS (SELECT 1 FROM message WHERE session_id = ?1 AND time_created >= ?2)"
    };
    c.query_row(sql, (session, since.unwrap_or(i64::MIN)), |r| r.get(0))
}
