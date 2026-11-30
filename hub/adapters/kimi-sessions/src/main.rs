//! `kimi-sessions`: an adapter that reads the conversation transcripts the
//! Kimi desktop app keeps on this machine and emits one thread per
//! conversation, a message per thing said and an activity per tool used.

mod conversations;
mod discover;
mod file;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use timneh_adapter_kit::filecursor::{COLD_MS, FileCursor, FileKey, FileState, Plan};
use timneh_adapter_kit::folders::{self, FolderCursors};
use timneh_adapter_kit::watch::{Changes, Watch};
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, MAX_CURSOR_CHARS, Manifest, Needs, PROTOCOL,
    Projects, RunsOn, Sensitivity, Suggests, Value, json, log, since, time,
};

use conversations::{Conversations, Titled};
use discover::Transcript;
use file::{FileReader, Outcome, Settings};

/// The app's data folder on macOS, under the home folder. Other systems
/// have no default: the folder must be given.
const DEFAULT_IN_HOME: &str = "Library/Application Support/kimi-desktop/daimon-share/daimon";

struct Kimi;

struct Config {
    folders: Vec<PathBuf>,
    settings: Settings,
}

fn config(v: &Value) -> Result<Config, String> {
    let given = ["folder", "folders"]
        .iter()
        .any(|k| v.get(*k).is_some_and(|x| !x.is_null()));
    if !given && !cfg!(target_os = "macos") {
        return Err(
            "set `folder` to the Kimi desktop data folder; this system has no default".into(),
        );
    }
    let folders = folders::from_settings(v, DEFAULT_IN_HOME)?;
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

impl Adapter for Kimi {
    fn manifest(&self) -> Manifest {
        let home = format!("~/{DEFAULT_IN_HOME}");
        Manifest {
            protocol: PROTOCOL,
            name: "kimi-sessions".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Kimi desktop sessions".into(),
            reads: "The conversation transcripts the Kimi desktop app keeps on this machine: what the person and the agent said, which tools the agent used, and each conversation's title and working directory.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                // The default folder on macOS; with `folder` or `folders`,
                // the same paths under each folder given.
                paths: vec![
                    format!("{home}/agents"),
                    format!("{home}/{}", conversations::INDEX),
                    "~/Library/Application Support/kimi-desktop/kimi-agent/conversation-titles.json".into(),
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
                            "outcome": {"enum": ["ok", "error"]}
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
                    "folder": folders::settings_schema("The Kimi desktop data folder, which holds `agents` and `runtime`. Default on macOS: Library/Application Support/kimi-desktop/daimon-share/daimon in the home folder; required elsewhere.")["folder"],
                    "folders": folders::settings_schema("")["folders"],
                    "exclude_places": {"type": "array", "items": {"type": "string"}, "description": "Working directories whose conversations are left out, with everything under them."}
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
            .filter(|f| std::fs::read_dir(f.join("agents")).is_err())
            .count();
        match (missing, c.folders.len()) {
            (0, _) => Ok(()),
            (_, 1) => Err("the folder has no readable agents folder".into()),
            (m, n) => Err(format!("{m} of {n} folders have no readable agents folder")),
        }
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let mut c = config(&call.config).map_err(Error::config)?;
        let roots: Vec<Option<PathBuf>> = c
            .folders
            .iter()
            .map(|f| f.canonicalize().ok().filter(|p| p.join("agents").is_dir()))
            .collect();
        let missing = roots.iter().filter(|r| r.is_none()).count();
        if missing == roots.len() {
            return Err(Error::source(if roots.len() == 1 {
                "the folder has no readable agents folder"
            } else {
                "no folder has a readable agents folder"
            }));
        }
        if missing > 0 {
            log(format!(
                "{missing} of {} folders cannot be read now; their positions are kept",
                roots.len()
            ));
        }
        let cursors =
            FolderCursors::decode(call.cursor.as_deref(), &c.folders).map_err(Error::cursor)?;
        let titled = cursors
            .cursors
            .iter()
            .map(|fc| Titled::decode(&fc.extra))
            .collect();
        let mut st = State {
            cursors,
            titled,
            folders: roots
                .into_iter()
                .map(|root| Folder {
                    convs: root.as_deref().map(Conversations::new),
                    root,
                    known: HashMap::new(),
                })
                .collect(),
            projects: Projects::new(),
        };
        // Threads have always carried their project here: nothing to give.
        st.cursors.earlier = false;
        c.settings.since = st.cursors.start(call.since);
        let mut more = full_pass(&c, &mut st, call, true)?;
        let mut last = cursor_line(&mut st, call, more, None)?;
        if !call.follow {
            return Ok(());
        }
        let mut targets: Vec<(PathBuf, bool)> = Vec::new();
        for root in st.folders.iter().filter_map(|f| f.root.as_ref()) {
            let found = discover::transcript_folders(root);
            if found.is_empty() {
                targets.push((root.join("agents"), true));
            }
            targets.extend(found.into_iter().map(|p| (p, true)));
        }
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
                full_pass(&c, &mut st, call, false)?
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
    /// The folder, resolved; `None` when it cannot be read now.
    root: Option<PathBuf>,
    /// Files seen, by identity, to look at again without a listing.
    known: HashMap<String, Transcript>,
    convs: Option<Conversations>,
}

/// What a call keeps between passes.
struct State {
    cursors: FolderCursors,
    /// The title each thread was written with, per folder.
    titled: Vec<Titled>,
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
    for (fc, t) in st.cursors.cursors.iter_mut().zip(&st.titled) {
        fc.extra = t.encode();
    }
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
fn full_pass(c: &Config, st: &mut State, call: &mut Collect, first: bool) -> Result<bool, Error> {
    let now = time::now_ms();
    let State {
        cursors,
        titled,
        folders,
        projects,
    } = st;
    for ((cursor, titled), folder) in cursors
        .cursors
        .iter_mut()
        .zip(titled.iter_mut())
        .zip(folders.iter_mut())
    {
        let (Some(root), Some(convs)) = (&folder.root, folder.convs.as_mut()) else {
            continue;
        };
        let changed = convs.refresh();
        let listed = discover::list(root);
        convs.relist(&listed);
        titled.keep_only(&convs.listed());
        let mut files: Vec<(FileKey, Transcript)> =
            listed.into_iter().map(|f| (f.key(), f)).collect();
        FileCursor::sort(&mut files, |(k, _)| k);
        let keys: Vec<FileKey> = files.iter().map(|(k, _)| k.clone()).collect();
        cursor.begin_run(&keys, now);
        folder.known = files
            .iter()
            .map(|(k, f)| (k.id.clone(), f.clone()))
            .collect();
        if let Some(at) = visit(c, cursor, convs, titled, projects, files, call, now)? {
            cursor.stop_before(&at);
            return Ok(true);
        }
        cursor.complete();
        // Titles given since the threads were written: at the start of a
        // call when the titles file is not as the cursor last saw it.
        if changed && (!first || titled.stamp != convs.titles_stamp()) {
            retitle(c, convs, titled, projects, call)?;
        }
        titled.stamp = convs.titles_stamp();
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
        titled,
        folders,
        projects,
    } = st;
    for ((cursor, titled), folder) in cursors
        .cursors
        .iter_mut()
        .zip(titled.iter_mut())
        .zip(folders.iter_mut())
    {
        let (Some(root), Some(convs)) = (folder.root.clone(), folder.convs.as_mut()) else {
            continue;
        };
        let changed = convs.refresh();
        let mut targets: HashMap<String, Transcript> = HashMap::new();
        for p in paths {
            let Some(f) = discover::one(&root, p) else {
                continue;
            };
            let key = f.key();
            cursor.touch(&key);
            convs.note(&f);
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
        let mut files: Vec<(FileKey, Transcript)> =
            targets.into_values().map(|f| (f.key(), f)).collect();
        FileCursor::sort(&mut files, |(k, _)| k);
        if visit(c, cursor, convs, titled, projects, files, call, now)?.is_some() {
            return Ok(true);
        }
        if changed {
            retitle(c, convs, titled, projects, call)?;
            titled.stamp = convs.titles_stamp();
        }
    }
    Ok(false)
}

/// Writes the thread line again, with its new title, for each thread
/// written before whose title has changed since. A title is an update of
/// the thread, not a record of its own.
fn retitle(
    c: &Config,
    convs: &mut Conversations,
    titled: &mut Titled,
    projects: &Projects,
    call: &mut Collect,
) -> Result<(), Error> {
    let mut listed: Vec<String> = convs.listed().into_iter().collect();
    listed.sort();
    for conv in listed {
        let Some(stored) = titled.get(&conv).map(str::to_string) else {
            continue;
        };
        if c.settings.excluded(convs.place(&conv)) || convs.mark(&conv) == stored {
            continue;
        }
        let (t, mark) = convs.describe(&conv, projects);
        call.thread(&t)?;
        titled.set(&conv, mark);
    }
    Ok(())
}

/// Reads each file from where the cursor says. Returns the file it stopped
/// at without finishing, if it stopped before the end.
#[allow(clippy::too_many_arguments)]
fn visit(
    c: &Config,
    cursor: &mut FileCursor,
    convs: &mut Conversations,
    titled: &mut Titled,
    projects: &Projects,
    files: Vec<(FileKey, Transcript)>,
    call: &mut Collect,
    now: i64,
) -> Result<Option<FileKey>, Error> {
    let mut bad = 0;
    let mut stopped = None;
    for (key, f) in &files {
        let id = key.id.clone();
        let cold = f.mtime_ms < now - COLD_MS;
        let (state, quiet) = match cursor.plan(&id) {
            Plan::Skip => continue,
            // Changed before `since`: it counts as read. A cold one is
            // summarised unread; one that may still grow is read without
            // writing anything, for its position.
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
        if state.complete && state.offset == f.size {
            if cold {
                cursor.settle(key, state, now, COLD_MS);
            }
            continue;
        }
        if call.stopping() || call.full() {
            stopped = Some(key.clone());
            break;
        }
        let conv = f.conversation.clone();
        let mut ensure = |call: &mut Collect| -> Result<bool, Error> {
            if c.settings.excluded(convs.place(&conv)) {
                return Ok(false);
            }
            if !call.thread_written(&conv) {
                let (t, mark) = convs.describe(&conv, projects);
                call.thread(&t)?;
                titled.set(&conv, mark);
            }
            Ok(true)
        };
        let mut reader = FileReader::new(f, &c.settings);
        reader.quiet = quiet;
        let outcome = reader.read(call, state, &mut ensure)?;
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

fn main() {
    timneh_adapter_kit::run(Kimi);
}
