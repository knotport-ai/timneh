//! `antigravity-sessions`: an adapter that reads the conversation index
//! Antigravity keeps on this machine and emits one thread per conversation
//! and a message per thing the person or the agent said, in the order they
//! said it.
//!
//! It reads only `conversation_summaries.db` in Antigravity's folder, never
//! writing to it (see the kit's `sqlite` module): the summaries table for
//! each conversation's title, workspace and parent, and the search index
//! for the text of its steps (see `steps`). A conversation that another
//! agent started is a child thread of the one it came from.
//!
//! What the index does not hold is not emitted. The agent's tool calls are
//! not in it, so there is no tool activity; the files under
//! `conversations/` that hold them are out of scope (encrypted, or opaque
//! encoded records). Steps carry no times of their own: only the last
//! thing the person said and the last step have one, and a thread has no
//! start time. With `since`, a conversation last changed before it counts
//! as read, and a step whose time is known and earlier is left out.

mod cursor;
mod pass;
mod rows;
mod steps;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use timneh_adapter_kit::folders;
use timneh_adapter_kit::sqlite::Store;
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, MAX_CURSOR_CHARS, Manifest, Needs, PROTOCOL,
    Projects, RunsOn, Sensitivity, Suggests, Value, json,
};

use cursor::Cursor;
use pass::{Reader, Settings};

struct Antigravity;

/// The database file in Antigravity's folder. Nothing else there is read.
const DATABASE: &str = "conversation_summaries.db";

struct Config {
    database: PathBuf,
    settings: Settings,
}

fn config(v: &Value) -> Result<Config, String> {
    if v.get("folders").is_some_and(|x| !x.is_null()) {
        return Err("give one `folder`; this adapter does not take `folders`".into());
    }
    let folder = match v.get("folder") {
        None | Some(Value::Null) => folders::from_settings(&json!({}), ".gemini/antigravity")?,
        Some(f @ Value::String(_)) => folders::from_settings(&json!({"folder": f}), "")?,
        Some(_) => return Err("`folder` must be a string".into()),
    }
    .remove(0);
    let flag = |k: &str, default: bool| -> Result<bool, String> {
        match v.get(k) {
            None | Some(Value::Null) => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("`{k}` must be true or false")),
        }
    };
    let exclude = match v.get("exclude_places") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or("`exclude_places` must be a list of strings")
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("`exclude_places` must be a list of strings".into()),
    };
    Ok(Config {
        database: folder.join(DATABASE),
        settings: Settings {
            children: flag("include_children", true)?,
            exclude,
            since: None,
        },
    })
}

impl Adapter for Antigravity {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "antigravity-sessions".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Antigravity conversations".into(),
            reads: "The conversation index Antigravity keeps on this machine: what the person and the agent said in each conversation.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                // The default; with `folder`, the same file in that folder.
                paths: vec!["~/.gemini/antigravity/conversation_summaries.db".into()],
                ..Needs::default()
            },
            kinds: vec![KindSpec { kind: Kind::Message, durable: false, schema: None }],
            suggests: Suggests {
                profile: Some("Sessions".into()),
                sensitivity: Some(Sensitivity::Normal),
                retention_days: None,
            },
            config: json!({
                "type": "object",
                "properties": {
                    "folder": {"type": "string", "description": "Antigravity's folder, which holds conversation_summaries.db. Default: .gemini/antigravity in the home folder."},
                    "include_children": {"type": "boolean", "default": true, "description": "Read conversations that another agent started."},
                    "exclude_places": {"type": "array", "items": {"type": "string"}, "description": "Workspace folders whose conversations are left out, with everything under them."}
                },
                "additionalProperties": false
            }),
            backfill: true,
            follow: true,
            since: true,
        }
    }

    fn capture(&self) -> Option<Capture> {
        Some(Capture::HostHistory)
    }

    fn check(&self, v: &Value) -> Result<(), String> {
        let c = config(v)?;
        let store = Store::new(&c.database);
        if !store.exists() {
            return Err("the folder has no Antigravity conversation index".into());
        }
        store.read(rows::check).map_err(|p| p.to_string())
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let mut c = config(&call.config).map_err(Error::config)?;
        let store = Store::new(&c.database);
        if !store.exists() {
            return Err(Error::source(
                "the folder has no Antigravity conversation index",
            ));
        }
        let mut cursor = Cursor::decode(call.cursor.as_deref()).map_err(Error::cursor)?;
        c.settings.since = cursor.start(call.since);
        let projects = Projects::new();
        let reader = Reader {
            store: &store,
            settings: &c.settings,
            projects: &projects,
        };
        let mut stamp = store.stamp();
        let mut more = reader.pass(&mut cursor, call)?;
        let mut last = cursor_line(&mut cursor, call, more, None)?;
        if !call.follow {
            return Ok(());
        }
        let mut last_full = Instant::now();
        loop {
            if !more {
                if !call.wait(POLL) {
                    return Ok(());
                }
                let now = store.stamp();
                if now == stamp && last_full.elapsed() < FULL_EVERY {
                    continue;
                }
                stamp = now;
            }
            last_full = Instant::now();
            let before = call.written();
            more = reader.pass(&mut cursor, call)?;
            let force = call.written() > before || more;
            last = cursor_line(
                &mut cursor,
                call,
                more,
                if force { None } else { Some(&last) },
            )?;
            if call.stopping() {
                return Ok(());
            }
        }
    }
}

/// How often a following call looks whether the database changed.
const POLL: Duration = Duration::from_millis(250);
/// How often it reads again without a sign of change.
const FULL_EVERY: Duration = Duration::from_secs(60);

/// Writes a cursor line unless it would repeat `last`. Returns the cursor.
fn cursor_line(
    cursor: &mut Cursor,
    call: &mut Collect,
    more: bool,
    last: Option<&str>,
) -> Result<String, Error> {
    let text = cursor.encode();
    if text.chars().count() > MAX_CURSOR_CHARS {
        return Err(Error::new("too_large", "the cursor grew too large"));
    }
    if last != Some(text.as_str()) {
        call.cursor(&text, more)?;
    }
    Ok(text)
}

fn main() {
    timneh_adapter_kit::run(Antigravity);
}
