//! The rows read from Antigravity's conversation index, and the queries
//! that read them.
//!
//! - `conversation_summaries`: one row per conversation, with `title`
//!   (often empty), `last_modified_time` and `last_user_input_time` as
//!   `2006-01-02 15:04:05.999999-07:00`, `workspace_uris` (a JSON list of
//!   `file:` addresses, or empty), `parent_conversation_id` (empty for a
//!   conversation the person began) and the step number of the last thing
//!   the person said.
//! - `conversation_parents`: a conversation and the one that started it.
//! - `conversations_fts`: the search index. A header row per conversation
//!   (`chunk_index` -1) holds its title, step count and, in nanoseconds,
//!   when it last changed and when its last step was made. Content rows
//!   (`chunk_index` 0 on) hold the text of a range of steps (see
//!   [`crate::steps`]).

use std::collections::BTreeMap;

use timneh_adapter_kit::sqlite::rusqlite::types::ValueRef;
use timneh_adapter_kit::sqlite::rusqlite::{self, Connection, Row};
use timneh_adapter_kit::{Value, serde_json, time};

#[derive(Debug, Clone, Default)]
pub struct Conversation {
    pub id: String,
    /// The summary's title, else the index's.
    pub title: Option<String>,
    pub workspace: Option<String>,
    pub parent: Option<String>,
    /// When it last changed, in milliseconds: the later of the summary's
    /// and the index's time.
    pub modified: i64,
    /// The step number of the last thing the person said, and when.
    pub last_input: Option<(i64, String)>,
    /// The number of the last step and when it was made.
    pub last_step: Option<(i64, String)>,
}

/// One content row of the index.
pub struct Chunk {
    pub user_offsets: Option<Vec<u8>>,
    pub agent_offsets: Option<Vec<u8>>,
    pub user_body: Vec<u8>,
    pub agent_body: Vec<u8>,
}

fn bytes(r: &Row, i: usize) -> rusqlite::Result<Option<Vec<u8>>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Text(b) | ValueRef::Blob(b) => Some(b.to_vec()),
        ValueRef::Integer(n) => Some(n.to_string().into_bytes()),
        _ => None,
    })
}

fn text(r: &Row, i: usize) -> rusqlite::Result<Option<String>> {
    Ok(bytes(r, i)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .filter(|s| !s.trim().is_empty()))
}

fn int(r: &Row, i: usize) -> rusqlite::Result<Option<i64>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => Some(n),
        ValueRef::Real(f) if f.is_finite() => Some(f as i64),
        ValueRef::Text(b) => std::str::from_utf8(b)
            .ok()
            .and_then(|s| s.trim().parse().ok()),
        _ => None,
    })
}

/// Errors when the tables or columns this adapter reads are missing.
pub fn check(c: &Connection) -> rusqlite::Result<()> {
    for sql in [
        "SELECT conversation_id, title, last_modified_time, workspace_uris, parent_conversation_id,
                last_user_input_time, last_user_input_step_index FROM conversation_summaries LIMIT 0",
        "SELECT conversation_id, chunk_index, last_modified_time, step_count, last_step_created_at,
                title, user_step_byte_offsets, agent_step_byte_offsets, user_body, agent_body
         FROM conversations_fts LIMIT 0",
    ] {
        c.prepare(sql)?;
    }
    Ok(())
}

fn table_exists(c: &Connection, name: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
}

/// A time in nanoseconds since the epoch, as the kit writes times.
fn from_ns(ns: i64) -> Option<String> {
    (ns > 0).then(|| time::rfc3339_ms(ns / 1_000_000))
}

/// Every conversation in the summaries or the index, in the order they
/// last changed.
pub fn conversations(c: &Connection) -> rusqlite::Result<Vec<Conversation>> {
    let mut all: BTreeMap<String, Conversation> = BTreeMap::new();
    let mut st = c.prepare(
        "SELECT conversation_id, title, last_modified_time, workspace_uris, parent_conversation_id,
                last_user_input_time, last_user_input_step_index FROM conversation_summaries",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let Some(id) = text(r, 0)? else { continue };
        let modified = text(r, 2)?
            .and_then(|t| time::parse_rfc3339_ms(&t))
            .unwrap_or(0);
        let last_input = match (int(r, 6)?, text(r, 5)?.and_then(|t| time::normalize(&t))) {
            (Some(step), Some(at)) if step >= 0 => Some((step, at)),
            _ => None,
        };
        all.insert(
            id.clone(),
            Conversation {
                id,
                title: text(r, 1)?,
                workspace: text(r, 3)?,
                parent: text(r, 4)?,
                modified,
                last_input,
                last_step: None,
            },
        );
    }
    let mut st = c.prepare(
        "SELECT conversation_id, last_modified_time, step_count, last_step_created_at, title
         FROM conversations_fts WHERE chunk_index = -1",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let Some(id) = text(r, 0)? else { continue };
        let conv = all.entry(id.clone()).or_insert_with(|| Conversation {
            id,
            ..Conversation::default()
        });
        if let Some(ns) = int(r, 1)? {
            conv.modified = conv.modified.max(ns / 1_000_000);
        }
        if let (Some(count), Some(at)) = (int(r, 2)?, int(r, 3)?.and_then(from_ns))
            && count > 0
        {
            conv.last_step = Some((count - 1, at));
        }
        if conv.title.is_none() {
            conv.title = text(r, 4)?;
        }
    }
    if table_exists(c, "conversation_parents")? {
        let mut st = c.prepare("SELECT conversation_id, parent_id FROM conversation_parents")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            if let (Some(id), Some(parent)) = (text(r, 0)?, text(r, 1)?)
                && let Some(conv) = all.get_mut(&id)
                && conv.parent.is_none()
            {
                conv.parent = Some(parent);
            }
        }
    }
    let mut out: Vec<Conversation> = all.into_values().collect();
    out.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}

/// The content rows of a conversation, in order.
pub fn chunks(c: &Connection, id: &str) -> rusqlite::Result<Vec<Chunk>> {
    let mut st = c.prepare(
        "SELECT user_step_byte_offsets, agent_step_byte_offsets, user_body, agent_body
         FROM conversations_fts WHERE conversation_id = ?1 AND chunk_index >= 0
         ORDER BY chunk_index",
    )?;
    let rows = st.query_map([id], |r| {
        Ok(Chunk {
            user_offsets: bytes(r, 0)?,
            agent_offsets: bytes(r, 1)?,
            user_body: bytes(r, 2)?.unwrap_or_default(),
            agent_body: bytes(r, 3)?.unwrap_or_default(),
        })
    })?;
    rows.collect()
}

/// The folder of the first local workspace in `workspace_uris`.
pub fn place(workspace: &str) -> Option<String> {
    let list: Vec<String> = match serde_json::from_str::<Value>(workspace) {
        Ok(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        _ => vec![workspace.to_string()],
    };
    list.iter().find_map(|u| file_path(u))
}

/// The path of a `file:` address on this machine.
fn file_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let path = match rest.find('/') {
        Some(0) => rest,
        Some(i) if &rest[..i] == "localhost" => &rest[i..],
        _ => return None,
    };
    let mut out = Vec::new();
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).copied().and_then(hex),
                b.get(i + 2).copied().and_then(hex),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    let mut p = String::from_utf8(out).ok()?;
    // A drive letter: file:///C:/work is C:/work.
    if p.as_bytes().get(2) == Some(&b':') && p.as_bytes()[1].is_ascii_alphabetic() {
        p.remove(0);
    }
    (!p.is_empty()).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert_eq!(
            place(r#"["file:///work/alpha"]"#).as_deref(),
            Some("/work/alpha")
        );
        assert_eq!(
            place(r#"["file:///work/beta%20two", "file:///x"]"#).as_deref(),
            Some("/work/beta two")
        );
        assert_eq!(place(r#"["file:///C:/work"]"#).as_deref(), Some("C:/work"));
        assert_eq!(place(r#"["file://localhost/w"]"#).as_deref(), Some("/w"));
        assert_eq!(place(r#"["vscode-remote://h/w"]"#), None);
        assert_eq!(place(r#"["file://server/share"]"#), None);
        assert_eq!(place("file:///w"), Some("/w".into()));
        assert_eq!(place("[]"), None);
    }
}
