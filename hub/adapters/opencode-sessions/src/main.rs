//! `opencode-sessions`: an adapter that reads the database opencode keeps
//! on this machine and emits one thread per session, a message per thing
//! said and an activity per tool call.
//!
//! It reads `opencode.db` in opencode's data folder, never writing to it
//! (see the kit's `sqlite` module). opencode keeps sessions in two sets of
//! tables, older (`session`, `message`, `part`) and newer (`session_v2`,
//! `session_message`); a database may have either or both, and both are
//! read. A turn in both sets is read once, from the older one.
//!
//! A session that another agent started (a subagent's) is a child thread
//! of the session it came from. What the person said (or, in a child
//! session, the agent that started it) and the agent's words are messages;
//! a compaction's summary is a system message. Tool calls are activities,
//! written once the tool finished. Reasoning, files, patches, steps and
//! text that opencode wrote itself are left out. A reply still being
//! written is read again until it is finished, or until it has not changed
//! for two hours.

mod cursor;
mod pass;
mod rows;
mod turns;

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

struct Opencode;

/// The database file in opencode's data folder.
const DATABASE: &str = "opencode.db";

struct Config {
    database: PathBuf,
    settings: Settings,
}

/// `$XDG_DATA_HOME/opencode` when that is set to an absolute path, else
/// `.local/share/opencode` in the home folder.
fn default_folder() -> Result<PathBuf, String> {
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
        let p = PathBuf::from(x);
        if p.is_absolute() {
            return Ok(p.join("opencode"));
        }
    }
    Ok(folders::from_settings(&json!({}), ".local/share/opencode")?.remove(0))
}

fn config(v: &Value) -> Result<Config, String> {
    if v.get("folders").is_some_and(|x| !x.is_null()) {
        return Err("give one `folder`; this adapter does not take `folders`".into());
    }
    let folder = match v.get("folder") {
        None | Some(Value::Null) => default_folder()?,
        Some(f @ Value::String(_)) => folders::from_settings(&json!({"folder": f}), "")?.remove(0),
        Some(_) => return Err("`folder` must be a string".into()),
    };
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

impl Adapter for Opencode {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "opencode-sessions".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "opencode sessions".into(),
            reads: "The database opencode keeps on this machine: what the person and the agents said, and which tools they used.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                // The defaults, as default_folder picks them: the first
                // when XDG_DATA_HOME is set to an absolute path, else the
                // second. With `folder`, opencode.db in that folder.
                paths: vec![
                    "$XDG_DATA_HOME/opencode/opencode.db".into(),
                    "~/.local/share/opencode/opencode.db".into(),
                ],
                ..Needs::default()
            },
            kinds: vec![
                KindSpec { kind: Kind::Message, durable: false, schema: None },
                KindSpec {
                    kind: Kind::Activity,
                    durable: false,
                    schema: Some(json!({
                        "type": "object",
                        "properties": {
                            "tool": {"type": "string"},
                            "outcome": {"enum": ["ok", "error", "no_result"]},
                            "duration_ms": {"type": "integer", "minimum": 0},
                            "exit_code": {"type": "integer"}
                        },
                        "required": ["tool", "outcome"]
                    })),
                },
            ],
            suggests: Suggests {
                profile: Some("Sessions".into()),
                sensitivity: Some(Sensitivity::Normal),
                retention_days: None,
            },
            config: json!({
                "type": "object",
                "properties": {
                    "folder": {"type": "string", "description": "opencode's data folder, which holds opencode.db. Default: opencode in $XDG_DATA_HOME, else .local/share/opencode in the home folder."},
                    "include_children": {"type": "boolean", "default": true, "description": "Read sessions that another agent started."},
                    "exclude_places": {"type": "array", "items": {"type": "string"}, "description": "Working directories whose sessions are left out, with everything under them."}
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
            return Err("the folder has no opencode database".into());
        }
        store.read(rows::check).map_err(|p| p.to_string())
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let mut c = config(&call.config).map_err(Error::config)?;
        let store = Store::new(&c.database);
        if !store.exists() {
            return Err(Error::source("the folder has no opencode database"));
        }
        let mut cursor = Cursor::decode(call.cursor.as_deref()).map_err(Error::cursor)?;
        c.settings.since = cursor.start(call.since);
        let projects = Projects::new();
        let mut reader = Reader::new(&store, &c.settings, &projects);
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
/// How often it reads again without a change, for replies left unfinished.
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
    timneh_adapter_kit::run(Opencode);
}
