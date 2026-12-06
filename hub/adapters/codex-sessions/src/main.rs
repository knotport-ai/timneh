//! `codex-sessions`: an adapter that reads the rollout files Codex keeps on
//! this machine and emits one thread per Codex thread, a message per thing
//! said and an activity per tool call.

mod discover;
mod index;
mod rollout;
mod words;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use timneh_adapter_kit::filecursor::{COLD_MS, FileCursor, FileKey, FileState, Plan};
use timneh_adapter_kit::folders::{self, FolderCursors};
use timneh_adapter_kit::watch::{Changes, Watch};
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, MAX_CURSOR_CHARS, Manifest, Needs, PROTOCOL,
    Projects, RunsOn, Sensitivity, Suggests, Thread, Value, json, log, since, time,
};

use rollout::{Outcome, RolloutReader, Settings};

struct Codex;

struct Config {
    folders: Vec<PathBuf>,
    settings: Settings,
}

fn config(v: &Value) -> Result<Config, String> {
    let folders = folders::from_settings(v, ".codex")?;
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
        folders,
        settings: Settings {
            children: flag("include_children", true)?,
            system: flag("include_system", false)?,
            exclude,
            since: None,
        },
    })
}

fn reachable(folder: &Path) -> bool {
    std::fs::read_dir(folder.join("sessions")).is_ok()
        || std::fs::read_dir(folder.join("archived_sessions")).is_ok()
}

impl Adapter for Codex {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "codex-sessions".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Codex sessions".into(),
            reads: "The rollout files Codex keeps on this machine: what the person and the agents said, and which tools they used.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                // The default folder; with `folder` or `folders`, the same
                // three paths under each folder given.
                paths: vec!["~/.codex/sessions".into(), "~/.codex/archived_sessions".into(), "~/.codex/session_index.jsonl".into()],
                ..Needs::default()
            },
            kinds: vec![
                KindSpec {
                    kind: Kind::Message,
                    durable: false,
                    schema: Some(json!({
                        "type": "object",
                        "properties": {
                            "phase": {"type": "string"},
                            "attachments": {"type": "integer", "minimum": 0}
                        }
                    })),
                },
                KindSpec {
                    kind: Kind::Activity,
                    durable: false,
                    schema: Some(json!({
                        "type": "object",
                        "properties": {
                            "tool": {"type": "string"},
                            "outcome": {"enum": ["ok", "error", "declined", "interrupted", "no_result", "other"]},
                            "server": {"type": "string"},
                            "exit_code": {"type": "integer"},
                            "files": {"type": "integer", "minimum": 0},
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
                        "properties": {"title": {"const": "name"}},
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
                    "folder": folders::settings_schema("The Codex folder. Default: .codex in the home folder.")["folder"],
                    "folders": folders::settings_schema("")["folders"],
                    "include_children": {"type": "boolean", "default": true, "description": "Read threads that another agent started."},
                    "include_system": {"type": "boolean", "default": false, "description": "Read automatic reviewer and other internal threads."},
                    "exclude_places": {"type": "array", "items": {"type": "string"}, "description": "Working directories whose threads are left out, with everything under them."}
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
        let missing = c.folders.iter().filter(|f| !reachable(f)).count();
        match (missing, c.folders.len()) {
            (0, _) => Ok(()),
            (_, 1) => Err("the folder has no readable sessions folder".into()),
            (m, n) => Err(format!(
                "{m} of {n} folders have no readable sessions folder"
            )),
        }
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let mut c = config(&call.config).map_err(Error::config)?;
        let roots: Vec<Option<PathBuf>> = c
            .folders
            .iter()
            .map(|f| reachable(f).then(|| f.canonicalize().ok()).flatten())
            .collect();
        let missing = roots.iter().filter(|r| r.is_none()).count();
        if missing == roots.len() {
            return Err(Error::source(if roots.len() == 1 {
                "the folder has no readable sessions folder"
            } else {
                "no folder has a readable sessions folder"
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
                .map(|root| Folder {
                    root,
                    known: HashMap::new(),
                    names: HashMap::new(),
                })
                .collect(),
            projects: Projects::new(),
        };
        c.settings.since = st.cursors.start(call.since);
        if st.cursors.earlier {
            give_projects(&c, &mut st, call)?;
            st.cursors.earlier = false;
            cursor_line(&mut st, call, true, None)?;
        }
        let mut more = full_pass(&c, &mut st, call)?;
        let mut last = cursor_line(&mut st, call, more, None)?;
        if !call.follow {
            return Ok(());
        }
        let targets: Vec<(PathBuf, bool)> = st
            .folders
            .iter()
            .filter_map(|f| f.root.clone())
            .flat_map(|root| {
                [
                    (root.join("sessions"), true),
                    (root.join("archived_sessions"), false),
                    (root, false),
                ]
            })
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
            let force = call.written() > before || more;
            last = cursor_line(&mut st, call, more, if force { None } else { Some(&last) })?;
        }
    }
}

/// How often a following call lists every file, besides the notifications.
const FULL_EVERY: Duration = Duration::from_secs(10);

/// One folder as a call knows it.
struct Folder {
    /// The folder, resolved; `None` when it cannot be read now.
    root: Option<PathBuf>,
    /// Rollouts seen, by identity, to look at again without a listing.
    known: HashMap<String, discover::Rollout>,
    /// Current thread names.
    names: HashMap<String, String>,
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

/// Every rollout of a folder, in the order passes visit them.
fn listing(root: &Path) -> Vec<(FileKey, discover::Rollout)> {
    let mut files: Vec<(FileKey, discover::Rollout)> = discover::list(root)
        .into_iter()
        .map(|f| (f.key(), f))
        .collect();
    FileCursor::sort(&mut files, |(k, _)| k);
    files
}

/// For a cursor of the format before projects: writes a thread line with
/// only the key and the project of each thread that cursor covers, so the
/// node's threads gain the project without any record being sent again.
fn give_projects(c: &Config, st: &mut State, call: &mut Collect) -> Result<(), Error> {
    let now = time::now_ms();
    let mut given = 0;
    for (folder, cursor) in st.folders.iter().zip(st.cursors.cursors.iter_mut()) {
        let Some(root) = &folder.root else { continue };
        let files = listing(root);
        let keys: Vec<FileKey> = files.iter().map(|(k, _)| k.clone()).collect();
        cursor.begin_run(&keys, now);
        for (key, f) in &files {
            // A file read before wrote its thread once its first line was
            // complete; one at offset 0 was left out or had no first line.
            let covered = match cursor.plan(&key.id) {
                Plan::Skip => true,
                Plan::Continue(s) => s.offset > 0,
                Plan::Start => false,
            };
            if !covered {
                continue;
            }
            let Some(meta) = rollout::read_meta(f) else {
                continue;
            };
            if !c.settings.includes(&meta) {
                continue;
            }
            if let Some(project) = rollout::project_of(&meta, &st.projects) {
                call.thread(&Thread::project_only(&meta.id, project))?;
                given += 1;
            }
        }
    }
    log(format!("gave {given} threads held before their project"));
    Ok(())
}

/// Lists every folder and reads what is new. Returns whether it stopped
/// early.
fn full_pass(c: &Config, st: &mut State, call: &mut Collect) -> Result<bool, Error> {
    for i in 0..st.folders.len() {
        if folder_pass(c, st, i, call)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Lists every rollout of folder `i`, reads what is new, then the names
/// given since the last pass. Returns whether it stopped early.
fn folder_pass(c: &Config, st: &mut State, i: usize, call: &mut Collect) -> Result<bool, Error> {
    let now = time::now_ms();
    let State {
        cursors,
        folders,
        projects,
    } = st;
    let (cursor, folder) = (&mut cursors.cursors[i], &mut folders[i]);
    let Some(root) = folder.root.clone() else {
        return Ok(false);
    };
    let files = listing(&root);
    let keys: Vec<FileKey> = files.iter().map(|(k, _)| k.clone()).collect();
    cursor.begin_run(&keys, now);
    folder.known = files
        .iter()
        .map(|(k, f)| (k.id.clone(), f.clone()))
        .collect();
    folder.names = index::names(&root);
    if let Some(at) = visit(c, cursor, folder, projects, &files, call, now)? {
        cursor.stop_before(&at);
        return Ok(true);
    }
    cursor.complete();
    names(c, &root, cursor, folder, projects, call)
}

/// Reads the rollouts a notification named and the rollouts that may still
/// grow, without listing the folders.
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
        let Some(root) = folder.root.clone() else {
            continue;
        };
        let mut targets: HashMap<String, discover::Rollout> = HashMap::new();
        let mut index_changed = false;
        for p in paths.iter().filter(|p| p.starts_with(&root)) {
            if p.file_name().is_some_and(|n| n == index::FILE) {
                index_changed = true;
                continue;
            }
            let Some(f) = discover::one(p) else { continue };
            let key = f.key();
            cursor.touch(&key);
            let id = key.id;
            folder.known.insert(id.clone(), f.clone());
            targets.insert(id, f);
        }
        for id in cursor.active_ids() {
            if targets.contains_key(&id) {
                continue;
            }
            if let Some(f) = folder.known.get(&id).and_then(|k| discover::one(&k.path)) {
                targets.insert(id, f);
            }
        }
        let mut files: Vec<(FileKey, discover::Rollout)> =
            targets.into_values().map(|f| (f.key(), f)).collect();
        FileCursor::sort(&mut files, |(k, _)| k);
        if visit(c, cursor, folder, projects, &files, call, now)?.is_some() {
            return Ok(true);
        }
        if index_changed {
            folder.names = index::names(&root);
            if names(c, &root, cursor, folder, projects, call)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Reads each rollout from where the cursor says. Returns the rollout it
/// stopped at without finishing, if it stopped before the end.
fn visit(
    c: &Config,
    cursor: &mut FileCursor,
    folder: &Folder,
    projects: &Projects,
    files: &[(FileKey, discover::Rollout)],
    call: &mut Collect,
    now: i64,
) -> Result<Option<FileKey>, Error> {
    let mut bad = 0;
    let mut stopped = None;
    for (key, f) in files {
        let id = key.id.clone();
        let (state, quiet) = match cursor.plan(&id) {
            Plan::Skip => continue,
            // Changed before `since`: it counts as read. A cold one is
            // summarised unread; one that may still grow is read without
            // writing anything, for its position.
            // (The real time: a compressed rollout's key carries none.)
            Plan::Start if since::file_read(c.settings.since, f.mtime_ms) => {
                if FileCursor::is_cold(f.mtime_ms, now) {
                    cursor.settle(key, FileState::start(), now, COLD_MS);
                    continue;
                }
                (FileState::start(), true)
            }
            Plan::Start => (FileState::start(), false),
            Plan::Continue(s) => (s, false),
        };
        let unchanged = state.complete && !f.compressed && state.offset == f.size;
        if unchanged {
            cursor.settle(key, state, now, COLD_MS);
            continue;
        }
        if call.stopping() || call.full() {
            stopped = Some(key.clone());
            break;
        }
        let mut reader = RolloutReader::new(f, &folder.names, &c.settings, projects);
        reader.quiet = quiet;
        let outcome = reader.read(call, state)?;
        bad += reader.bad_lines;
        match outcome {
            Outcome::Stopped(s) => {
                cursor.keep(&id, s);
                stopped = Some(key.clone());
                break;
            }
            Outcome::End(s) => cursor.settle(key, s, now, COLD_MS),
        }
    }
    if bad > 0 {
        log(format!("{bad} lines were not JSON and were skipped"));
    }
    Ok(stopped)
}

/// Thread titles for the names given since the last look at the index.
/// A cursor from before name events reads the index again from its start,
/// once, so the threads named then gain theirs. Returns whether it stopped
/// early.
fn names(
    c: &Config,
    root: &Path,
    cursor: &mut FileCursor,
    folder: &Folder,
    projects: &Projects,
    call: &mut Collect,
) -> Result<bool, Error> {
    let pos = cursor
        .extra
        .get("i")
        .and_then(Value::as_array)
        .filter(|_| cursor.extra.get("t").is_some())
        .map(|a| {
            (
                a.first().and_then(Value::as_u64).unwrap_or(0),
                a.get(1).and_then(Value::as_str).unwrap_or("").to_string(),
            )
        })
        .unwrap_or((0, String::new()));
    let mut find = finder(&folder.known, root);
    let (pos, stopped) = index::titles(root, pos, &mut find, &c.settings, projects, call)?;
    cursor.extra = json!({"i": [pos.0, pos.1], "t": 1});
    Ok(stopped)
}

/// Finds the rollout of a thread among `known`, the rollouts this call has
/// seen, else in a listing of `root` made on the first miss. A thread named
/// just after its rollout began can be missing from the pass's listing.
fn finder<'a>(
    known: &'a HashMap<String, discover::Rollout>,
    root: &'a Path,
) -> impl FnMut(&str) -> Option<discover::Rollout> + 'a {
    let by_thread: HashMap<&str, &discover::Rollout> = known
        .values()
        .filter_map(|f| Some((f.thread_id()?, f)))
        .collect();
    let mut listed: Option<HashMap<String, discover::Rollout>> = None;
    move |id| match by_thread.get(id) {
        Some(f) => Some((*f).clone()),
        None => listed
            .get_or_insert_with(|| {
                discover::list(root)
                    .into_iter()
                    .filter_map(|f| Some((f.thread_id()?.to_string(), f)))
                    .collect()
            })
            .get(id)
            .cloned(),
    }
}

fn main() {
    timneh_adapter_kit::run(Codex);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_rollout_begun_after_the_listing_is_found() {
        let root = std::env::temp_dir().join(format!("codex-finder-{}", std::process::id()));
        let day = root.join("sessions/2026/01/02");
        fs::create_dir_all(&day).unwrap();
        let id = "01234567-89ab-7cde-8f01-23456789abcd";
        let name = format!("rollout-2026-01-02T03-04-05-{id}.jsonl");
        // The pass listed the folder before the rollout began.
        let known = HashMap::new();
        let mut find = finder(&known, &root);
        fs::write(day.join(&name), "{}\n").unwrap();
        assert_eq!(find(id).map(|f| f.name), Some(name));
        assert!(find("01234567-89ab-7cde-8f01-000000000000").is_none());
        fs::remove_dir_all(&root).unwrap();
    }
}
