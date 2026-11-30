//! `workbuddy-sessions`: an adapter that reads the session files WorkBuddy
//! keeps on this machine and emits one thread per session, a message per
//! thing said and an activity per tool call.

mod discover;
mod file;
mod lines;
mod state;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use timneh_adapter_kit::filecursor::{COLD_MS, FileCursor, FileKey, FileState, Plan};
use timneh_adapter_kit::folders::{self, FolderCursors};
use timneh_adapter_kit::lines::{Resume, open_at};
use timneh_adapter_kit::watch::{Changes, Watch};
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, MAX_CURSOR_CHARS, Manifest, Needs, PROTOCOL,
    Projects, RunsOn, Sensitivity, Suggests, Value, json, log, since, time,
};

use discover::SessionFile;
use file::{FileReader, Outcome, Settings};
use state::FileExtra;

struct WorkBuddy;

struct Config {
    folders: Vec<PathBuf>,
    settings: Settings,
}

fn config(v: &Value) -> Result<Config, String> {
    let folders = folders::from_settings(v, ".workbuddy-ai")?;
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
        folders,
        settings: Settings {
            exclude,
            since: None,
        },
    })
}

impl Adapter for WorkBuddy {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "workbuddy-sessions".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "WorkBuddy sessions".into(),
            reads: "The session files WorkBuddy keeps on this machine: what the person and the agent said, and which tools the agent used.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                // The default folder; with `folder` or `folders`, `projects`
                // under each folder given.
                paths: vec!["~/.workbuddy-ai/projects".into()],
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
                            "duration_ms": {"type": "integer", "minimum": 0}
                        },
                        "required": ["tool", "outcome"]
                    })),
                },
                KindSpec {
                    kind: Kind::Event,
                    durable: false,
                    schema: Some(json!({
                        "type": "object",
                        "properties": {"title": {"enum": ["generated"]}},
                        "required": ["title"]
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
                    "folder": folders::settings_schema("The WorkBuddy folder. Default: .workbuddy-ai in the home folder.")["folder"],
                    "folders": folders::settings_schema("")["folders"],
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
        let missing = c
            .folders
            .iter()
            .filter(|f| std::fs::read_dir(f.join("projects")).is_err())
            .count();
        match (missing, c.folders.len()) {
            (0, _) => Ok(()),
            (_, 1) => Err("the folder has no readable projects folder".into()),
            (m, n) => Err(format!(
                "{m} of {n} folders have no readable projects folder"
            )),
        }
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let mut c = config(&call.config).map_err(Error::config)?;
        let roots: Vec<Option<PathBuf>> = c
            .folders
            .iter()
            .map(|f| {
                f.join("projects")
                    .canonicalize()
                    .ok()
                    .filter(|p| p.is_dir())
            })
            .collect();
        let missing = roots.iter().filter(|r| r.is_none()).count();
        if missing == roots.len() {
            return Err(Error::source(if roots.len() == 1 {
                "the folder has no readable projects folder"
            } else {
                "no folder has a readable projects folder"
            }));
        }
        if missing > 0 {
            log(format!(
                "{missing} of {} folders cannot be read now; their positions are kept",
                roots.len()
            ));
        }
        let mut st = State {
            cursors: FolderCursors::decode(call.cursor.as_deref(), &c.folders)
                .map_err(Error::cursor)?,
            folders: roots
                .into_iter()
                .map(|projects| Folder {
                    projects,
                    known: HashMap::new(),
                })
                .collect(),
            projects: Projects::new(),
        };
        // Threads have always carried their project here: nothing to give.
        st.cursors.earlier = false;
        c.settings.since = st.cursors.start(call.since);
        let mut more = full_pass(&c, &mut st, call)?;
        let mut last = cursor_line(&mut st, call, more, None)?;
        if !call.follow {
            return Ok(());
        }
        let targets: Vec<(PathBuf, bool)> = st
            .folders
            .iter()
            .filter_map(|f| Some((f.projects.clone()?, true)))
            .collect();
        let watch = Watch::new(&targets);
        let full_every = if watch.working() {
            FULL_EVERY
        } else {
            Duration::from_secs(1)
        };
        let mut last_full = Instant::now();
        loop {
            if call.stopping() {
                return Ok(());
            }
            let changes = if more {
                Changes::default()
            } else {
                match watch.wait(call, Duration::from_secs(1)) {
                    Some(ch) => ch,
                    None => return Ok(()),
                }
            };
            let before = call.written();
            more = if more || changes.rescan || last_full.elapsed() >= full_every {
                last_full = Instant::now();
                full_pass(&c, &mut st, call)?
            } else {
                quick_pass(&c, &mut st, &changes.paths, call)?
            };
            if call.written() > before || more {
                last = cursor_line(&mut st, call, more, None)?;
            } else {
                last = cursor_line(&mut st, call, more, Some(&last))?;
            }
        }
    }
}

/// How often a following call lists every file, besides the notifications.
const FULL_EVERY: Duration = Duration::from_secs(10);

/// One folder as a call knows it.
struct Folder {
    /// Its `projects` folder, resolved; `None` when it cannot be read now.
    projects: Option<PathBuf>,
    /// Files seen, by identity, to look at again without a listing.
    known: HashMap<String, SessionFile>,
}

/// What a call keeps between passes.
struct State {
    cursors: FolderCursors,
    folders: Vec<Folder>,
    projects: Projects,
}

/// Writes a cursor line unless it would repeat `last`. Returns the cursor.
fn cursor_line(
    st: &mut State,
    call: &mut Collect,
    more: bool,
    last: Option<&str>,
) -> Result<String, Error> {
    let text = st
        .cursors
        .encode(MAX_CURSOR_CHARS)
        .map_err(|m| Error::new("too_large", m))?;
    if last != Some(text.as_str()) {
        call.cursor(&text, more)?;
    }
    Ok(text)
}

/// Lists every file and reads what is new. Returns whether it stopped early.
fn full_pass(c: &Config, st: &mut State, call: &mut Collect) -> Result<bool, Error> {
    let now = time::now_ms();
    let State {
        cursors,
        folders,
        projects,
    } = st;
    for (cursor, folder) in cursors.cursors.iter_mut().zip(folders.iter_mut()) {
        let Some(root) = &folder.projects else {
            continue;
        };
        let mut files: Vec<(FileKey, SessionFile)> = discover::list(root)
            .into_iter()
            .map(|f| (f.key(), f))
            .collect();
        FileCursor::sort(&mut files, |(k, _)| k);
        let keys: Vec<FileKey> = files.iter().map(|(k, _)| k.clone()).collect();
        cursor.begin_run(&keys, now);
        folder.known = files
            .iter()
            .map(|(k, f)| (k.id.clone(), f.clone()))
            .collect();
        match visit(c, cursor, projects, files, call, now)? {
            Some(at) => {
                cursor.stop_before(&at);
                return Ok(true);
            }
            None => cursor.complete(),
        }
    }
    Ok(false)
}

/// Reads the files a notification named and the files that may still grow,
/// without listing the folders.
fn quick_pass(
    c: &Config,
    st: &mut State,
    paths: &[PathBuf],
    call: &mut Collect,
) -> Result<bool, Error> {
    let now = time::now_ms();
    let State {
        cursors,
        folders,
        projects,
    } = st;
    for (cursor, folder) in cursors.cursors.iter_mut().zip(folders.iter_mut()) {
        let Some(root) = folder.projects.clone() else {
            continue;
        };
        let mut targets: HashMap<String, SessionFile> = HashMap::new();
        for p in paths {
            let Some(f) = discover::one(&root, p) else {
                continue;
            };
            let key = f.key();
            cursor.touch(&key);
            folder.known.insert(key.id.clone(), f.clone());
            targets.insert(key.id, f);
        }
        for id in cursor.active_ids() {
            if targets.contains_key(&id) {
                continue;
            }
            if let Some(f) = folder
                .known
                .get(&id)
                .and_then(|k| discover::one(&root, &k.path))
            {
                targets.insert(id, f);
            }
        }
        let mut files: Vec<(FileKey, SessionFile)> =
            targets.into_values().map(|f| (f.key(), f)).collect();
        FileCursor::sort(&mut files, |(k, _)| k);
        if visit(c, cursor, projects, files, call, now)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Reads each file from where the cursor says. Returns the file it stopped
/// at without finishing, if it stopped before the end.
fn visit(
    c: &Config,
    cursor: &mut FileCursor,
    projects: &Projects,
    files: Vec<(FileKey, SessionFile)>,
    call: &mut Collect,
    now: i64,
) -> Result<Option<FileKey>, Error> {
    let mut bad = 0;
    let mut stopped = None;
    for (key, f) in &files {
        let id = key.id.clone();
        let cold = f.mtime_ms < now - COLD_MS;
        let (mut state, quiet) = match cursor.plan(&id) {
            Plan::Skip => continue,
            // Changed before `since`: it counts as read. A cold one is
            // summarised unread; one that may still grow is read without
            // writing anything, for its position and waiting calls.
            Plan::Start if since::file_read(c.settings.since, f.mtime_ms) => {
                if cold {
                    cursor.settle(key, FileState::start(), now, COLD_MS);
                    continue;
                }
                (FileState::start(), true)
            }
            Plan::Start => (FileState::start(), false),
            Plan::Continue(s) => (s, false),
        };
        let mut extra = FileExtra::decode(&state.extra);
        // An agent's message was still being written when the file was
        // read: once the file changes, read again from that message, but
        // only such messages up to where the last read ended. When the
        // bytes before that position changed, the read starts again from
        // the beginning anyway.
        let mut replay = None;
        if state.complete
            && let Some(d) = extra.deferred.take_if(|d| d.mtime_ms != f.mtime_ms)
            && matches!(
                open_at(&f.path, state.offset, &state.tail),
                Ok(Resume::Continue(_))
            )
        {
            replay = Some((state.offset, d.ids));
            state.offset = d.offset;
            state.tail = d.tail;
            state.complete = false;
        }
        let unchanged = state.complete && state.offset == f.size;
        if unchanged && extra.ready.is_empty() && (extra.pending.is_empty() || !cold) {
            if cold {
                cursor.settle(key, state, now, COLD_MS);
            }
            continue;
        }
        if call.stopping() || call.full() {
            stopped = Some(key.clone());
            break;
        }
        let mut reader = FileReader::new(f, &c.settings, projects, extra);
        reader.quiet = quiet;
        reader.replay = replay;
        let outcome = reader.read(call, state)?;
        bad += reader.bad_lines;
        match outcome {
            Outcome::Stopped(s) => {
                cursor.keep(&id, s);
                stopped = Some(key.clone());
                break;
            }
            Outcome::End(s) => finish(cursor, key, f, s, &mut reader, call, now)?,
        }
    }
    if bad > 0 {
        log(format!("{bad} lines were not JSON and were skipped"));
    }
    Ok(stopped)
}

/// Settles a file read to its end. A cold file first writes the tool calls
/// still waiting, without an outcome, since no result will come.
fn finish(
    cursor: &mut FileCursor,
    key: &FileKey,
    f: &SessionFile,
    mut st: FileState,
    reader: &mut FileReader,
    call: &mut Collect,
    now: i64,
) -> Result<(), Error> {
    if f.mtime_ms < now - COLD_MS {
        reader.abandon_pending();
        reader.drain(call)?;
        st.extra = reader.extra.encode();
        if !reader.extra.ready.is_empty() {
            st.complete = true;
            cursor.keep(&key.id, st);
            return Ok(());
        }
    }
    cursor.settle(key, st, now, COLD_MS);
    Ok(())
}

fn main() {
    timneh_adapter_kit::run(WorkBuddy);
}
