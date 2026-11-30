//! Read visible messages from explicitly selected JSONL session storage.

mod documents;
mod messages;
mod places;
mod routing;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use timneh_adapter_kit::filecursor::{COLD_MS, FileCursor, FileKey, FileState, Plan};
use timneh_adapter_kit::lines::{self, Resume};
use timneh_adapter_kit::watch::Watch;
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, MAX_CURSOR_CHARS, Manifest, Needs, PROTOCOL,
    Record, Role, RunsOn, StartedBy, Suggests, Thread, Value, hash, json, normal_project, time,
};

const CURSOR_WITH_TRANSCRIPT_PLACE: u64 = 1;

fn valid_place(path: &str) -> bool {
    path.len() <= 4096 && !path.chars().any(char::is_control) && Path::new(path).is_absolute()
}

#[derive(Default)]
struct Workspace {
    place: Option<String>,
    project: Option<String>,
}

fn workspaces(config: &Value) -> Result<BTreeMap<String, Workspace>, String> {
    let Some(raw) = config.get("workspaces") else {
        return Ok(BTreeMap::new());
    };
    let entries = raw.as_object().ok_or("workspaces must be an object")?;
    entries
        .iter()
        .map(|(key, raw)| {
            let raw = raw.as_object().ok_or("each workspace must be an object")?;
            let place = raw
                .get("place")
                .map(|value| {
                    value
                        .as_str()
                        .filter(|path| valid_place(path))
                        .map(str::to_owned)
                        .ok_or("workspace place must be an absolute path")
                })
                .transpose()?;
            let project = raw
                .get("project")
                .map(|value| {
                    value
                        .as_str()
                        .and_then(normal_project)
                        .ok_or("workspace project must be a network repository address")
                })
                .transpose()?;
            Ok((key.clone(), Workspace { place, project }))
        })
        .collect()
}

fn only_mapped(config: &Value) -> Result<bool, String> {
    config.get("only_mapped").map_or(Ok(false), |value| {
        value
            .as_bool()
            .ok_or_else(|| "only_mapped must be a boolean".into())
    })
}

struct Sessions {
    local: bool,
}

struct LocalScope {
    created_after_ms: Option<i64>,
    exclude_workspaces: BTreeSet<String>,
    include_chats: bool,
}

impl LocalScope {
    fn from_config(config: &Value) -> Result<Self, String> {
        let created_after_ms = match (config.get("history"), config.get("created_after_ms")) {
            (Some(history), None) if history == "all" => None,
            (None, Some(cutoff)) => Some(
                cutoff
                    .as_i64()
                    .filter(|ms| *ms > 0)
                    .ok_or("set created_after_ms to the enrollment time in Unix milliseconds")?,
            ),
            _ => return Err("set either history to all or created_after_ms".into()),
        };
        let mut exclude_workspaces = BTreeSet::new();
        if let Some(excluded) = config.get("exclude_workspaces") {
            for value in excluded
                .as_array()
                .ok_or("exclude_workspaces must be an array")?
            {
                let name = value
                    .as_str()
                    .filter(|name| {
                        let directory = match name.strip_prefix("cloud/") {
                            Some(directory) if directory.starts_with("user-") => directory,
                            Some(_) => return false,
                            None => name,
                        };
                        !directory.is_empty()
                            && !matches!(directory, "." | "..")
                            && !directory.contains(['/', '\\'])
                            && !directory.chars().any(char::is_control)
                    })
                    .ok_or("exclude_workspaces must contain workspace directory names")?;
                exclude_workspaces.insert(name.to_owned());
            }
        }
        let include_chats = config.get("include_chats").map_or(Ok(true), |value| {
            value.as_bool().ok_or("include_chats must be a boolean")
        })?;
        if !include_chats && created_after_ms.is_some() {
            return Err("include_chats can only be disabled with history set to all".into());
        }
        Ok(Self {
            created_after_ms,
            exclude_workspaces,
            include_chats,
        })
    }

    fn allows_root_directory(&self, name: &str) -> bool {
        !name.starts_with('.')
            && !matches!(name.to_ascii_lowercase().as_str(), "cache" | "caches")
            && (!name.eq_ignore_ascii_case("cloud")
                || (name == "cloud" && self.created_after_ms.is_none()))
    }
}

fn projects(config: &Value) -> Result<PathBuf, String> {
    let folder = config
        .get("folder")
        .and_then(Value::as_str)
        .map(PathBuf::from);
    match folder {
        Some(path) if path.is_absolute() => Ok(path.join("projects")),
        _ => Err("set folder to the absolute session storage path".into()),
    }
}

struct Session {
    workspace: String,
    path: PathBuf,
    key: FileKey,
    kind: StorageKind,
    stamp: Option<(i64, u64)>,
}

#[derive(Clone, Copy)]
enum StorageKind {
    Transcript,
    Memory,
    Task,
}

fn files(
    projects: &Path,
    folder: &Path,
    sessions: &mut Vec<Session>,
    allowed: Option<&BTreeMap<String, Workspace>>,
    local: Option<&LocalScope>,
) -> std::io::Result<()> {
    let relative_folder = folder
        .strip_prefix(projects)
        .unwrap_or(folder)
        .to_string_lossy();
    let include_folder = allowed
        .is_none_or(|allowed| allowed.contains_key(relative_folder.as_ref()))
        && local.is_none_or(|scope| !scope.exclude_workspaces.contains(relative_folder.as_ref()));
    let allow_cached_sessions = relative_folder == "cloud"
        && local.is_none_or(|scope| scope.created_after_ms.is_none())
        && allowed.is_none_or(|map| map.keys().any(|key| key.starts_with("cloud/user-")));
    if !include_folder && !allow_cached_sessions {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if allow_cached_sessions
            && kind.is_dir()
            && entry.file_name().to_string_lossy().starts_with("user-")
        {
            files(projects, &path, sessions, allowed, local)?;
            continue;
        }
        if !include_folder || !kind.is_file() || path.extension().is_none_or(|ext| ext != "jsonl") {
            continue;
        }
        let meta = entry.metadata()?;
        let modified = meta.modified()?;
        let created = meta.created();
        if let Some(cutoff) = local.and_then(|scope| scope.created_after_ms)
            && !created
                .as_ref()
                .is_ok_and(|created| time::system_ms(*created) > cutoff)
        {
            continue;
        }
        let created = created.unwrap_or(modified);
        let relative = path.strip_prefix(projects).unwrap_or(&path);
        let workspace = relative
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_string_lossy();
        sessions.push(Session {
            workspace: workspace.into_owned(),
            key: FileKey::new(
                &relative.to_string_lossy(),
                time::system_ms(created),
                time::system_ms(modified),
            ),
            path,
            kind: StorageKind::Transcript,
            stamp: None,
        });
    }
    Ok(())
}

fn projects_directory(projects: &Path) -> std::io::Result<fs::ReadDir> {
    if !fs::symlink_metadata(projects)?.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "expected a regular projects directory",
        ));
    }
    fs::read_dir(projects)
}

fn listing(
    projects: &Path,
    allowed: Option<&BTreeMap<String, Workspace>>,
    local: Option<&LocalScope>,
) -> std::io::Result<Vec<Session>> {
    let mut sessions = Vec::new();
    let directories = match projects_directory(projects) {
        Ok(directories) => directories,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && local.is_some_and(|scope| scope.created_after_ms.is_none())
                && documents::has_root(projects) =>
        {
            return Ok(sessions);
        }
        Err(error) => return Err(error),
    };
    for workspace in directories {
        let workspace = workspace?;
        if workspace.file_type()?.is_dir()
            && local.is_none_or(|scope| {
                workspace
                    .file_name()
                    .to_str()
                    .is_some_and(|name| scope.allows_root_directory(name))
            })
        {
            files(projects, &workspace.path(), &mut sessions, allowed, local)?;
        }
    }
    Ok(sessions)
}

fn read_session(
    call: &mut Collect,
    session: &Session,
    workspace: Option<&Workspace>,
    local: Option<&LocalScope>,
    mut state: FileState,
) -> Result<(FileState, bool), Error> {
    let mut deferred = state.extra["deferred"].as_array().and_then(|parts| {
        Some((
            parts.first()?.as_u64()?,
            parts.get(1)?.as_str()?.to_string(),
            parts.get(2)?.as_i64()?,
        ))
    });
    // A progress row may be replaced in place after later records were
    // written. Revisit its position only after the file has changed.
    if state.complete
        && deferred
            .as_ref()
            .is_some_and(|(_, _, mtime)| *mtime != session.key.mtime_ms)
        && let Some((offset, tail, _)) = deferred.take()
    {
        state.offset = offset;
        state.tail = tail;
    }
    let source_error = |_| Error::source("could not read a session transcript");
    let mut reader =
        match lines::open_at(&session.path, state.offset, &state.tail).map_err(source_error)? {
            Resume::Continue(reader) => reader,
            Resume::Restart => {
                state = FileState::start();
                deferred = None;
                let Resume::Continue(reader) =
                    lines::open_at(&session.path, 0, "").map_err(source_error)?
                else {
                    return Err(Error::source("could not restart the session transcript"));
                };
                reader
            }
        };
    let mut row = Vec::new();
    while !call.full() && !call.stopping() {
        let before = (reader.pos(), reader.tail());
        let Some(offset) = reader.next_line(&mut row).map_err(source_error)? else {
            break;
        };
        let Ok(value) = timneh_adapter_kit::serde_json::from_slice::<Value>(&row) else {
            continue;
        };
        if messages::in_progress(&value) {
            deferred.get_or_insert((before.0, before.1, session.key.mtime_ms));
            continue;
        }
        let Some(message) = messages::read(&value) else {
            continue;
        };
        if let Some(cutoff) = local.and_then(|scope| scope.created_after_ms)
            && state.extra["local_session"].is_null()
        {
            if message
                .at
                .as_deref()
                .and_then(time::parse_rfc3339_ms)
                .is_some_and(|at| at < cutoff)
            {
                // A newly copied or replaced transcript can contain an older chat.
                let mut skipped = FileState::start();
                skipped.complete = true;
                return Ok((skipped, false));
            }
            if !state.extra.is_object() {
                state.extra = json!({});
            }
            state.extra["local_session"] = json!(true);
        }
        let mapped_place = workspace.and_then(|workspace| workspace.place.as_ref());
        let discovered_place = value["cwd"].as_str().filter(|cwd| valid_place(cwd));
        let learned_place =
            mapped_place.is_none() && state.extra["place"].is_null() && discovered_place.is_some();
        if learned_place {
            if !state.extra.is_object() {
                state.extra = json!({});
            }
            state.extra["place"] = json!(discovered_place);
        }
        let key = &session.key.id;
        if !call.thread_written(key) || learned_place {
            let first_message = state.extra["started_by"].is_null();
            let started = match state.extra["started_by"].as_str() {
                Some("person") => StartedBy::Person,
                Some("agent") => StartedBy::Agent,
                _ if message.role == Role::Person => StartedBy::Person,
                _ => StartedBy::Agent,
            };
            if !state.extra.is_object() {
                state.extra = json!({});
            }
            state.extra["started_by"] = json!(if started == StartedBy::Person {
                "person"
            } else {
                "agent"
            });
            let mut thread = Thread::new(key, started);
            if first_message {
                thread.started_at.clone_from(&message.at);
                thread.title = message
                    .text
                    .lines()
                    .next()
                    .map(|line| line.chars().take(80).collect());
            }
            if let Some(workspace) = workspace {
                thread.project.clone_from(&workspace.project);
            }
            thread.place = mapped_place
                .map(String::as_str)
                .or_else(|| state.extra["place"].as_str())
                .map(str::to_owned);
            call.thread(&thread)?;
        }
        let mut record = Record::message(
            format!("{key}:{}", hash::short(message.id.as_bytes())),
            message.role,
            message.text,
        )
        .thread(key)
        .seq(offset as i64);
        if let Some(at) = message.at {
            record = record.occurred_at(at);
        }
        call.record(record)?;
    }
    let interrupted = call.full() || call.stopping();
    state.offset = reader.pos();
    state.tail = reader.tail();
    state.complete = !interrupted;
    if let Some((offset, tail, mtime)) = deferred {
        if !state.extra.is_object() {
            state.extra = json!({});
        }
        state.extra["deferred"] = json!([offset, tail, mtime]);
    } else if let Some(extra) = state.extra.as_object_mut() {
        extra.remove("deferred");
    }
    Ok((state, interrupted))
}

fn pass(call: &mut Collect, source: &Source, cursor: &mut FileCursor) -> Result<bool, Error> {
    let now = time::now_ms();
    let mut sessions = if source
        .local
        .as_ref()
        .is_none_or(|scope| scope.include_chats)
    {
        listing(
            &source.projects,
            source.restrict.then_some(&source.workspaces),
            source.local.as_ref(),
        )
        .map_err(|_| Error::source("could not list session transcripts"))?
    } else {
        Vec::new()
    };
    if source.all_history() {
        documents::list(&source.projects, &mut sessions)
            .map_err(|_| Error::source("could not list saved app context"))?;
    }
    FileCursor::sort(&mut sessions, |session| &session.key);
    let keys: Vec<_> = sessions.iter().map(|session| session.key.clone()).collect();
    cursor.begin_run(&keys, now);
    // Restore only thread metadata covered by the old cursor. Sending
    // message bodies again could recover records the owner meant to expire.
    if cursor.extra["transcript_place"] != CURSOR_WITH_TRANSCRIPT_PLACE {
        places::restore(call, source, &sessions, cursor)?;
    }
    for session in &sessions {
        let key = &session.key;
        if call.full() || call.stopping() {
            cursor.stop_before(key);
            return Ok(true);
        }
        let state = match cursor.plan(&key.id) {
            Plan::Skip => continue,
            Plan::Start => FileState::start(),
            Plan::Continue(state) => state,
        };
        let (state, interrupted) = match session.kind {
            StorageKind::Transcript => read_session(
                call,
                session,
                source.workspaces.get(&session.workspace),
                source.local.as_ref(),
                state,
            )?,
            _ => (documents::read(call, session, state)?, false),
        };
        if state.complete && state.extra["deferred"].is_null() {
            cursor.settle(key, state, now, COLD_MS);
        } else {
            cursor.keep(&key.id, state);
        }
        if interrupted {
            cursor.stop_before(key);
            return Ok(true);
        }
    }
    cursor.complete();
    Ok(false)
}

impl Adapter for Sessions {
    fn capture(&self) -> Option<Capture> {
        Some(Capture::HostHistory)
    }

    fn manifest(&self) -> Manifest {
        let (name, title, reads, paths, config) = if self.local {
            (
                "jsonl-local-sessions",
                "On-device app context",
                "Visible messages, saved memory notes, and tasks stored in the selected folder.",
                vec![
                    "projects/<workspace>/<session>.jsonl under the selected folder".into(),
                    "projects/cloud/user-<session>/<session>.jsonl under the selected folder"
                        .into(),
                    "memory/<note>.md under the selected folder".into(),
                    "tasks/<bucket>/<task>.json under the selected folder".into(),
                ],
                json!({
                    "type": "object",
                    "properties": {
                        "folder": {"type": "string", "description": "Absolute session storage path"},
                        "history": {"type": "string", "enum": ["all"], "description": "Read existing and future sessions, including supported on-disk mirrors"},
                        "created_after_ms": {"type": "integer", "minimum": 1, "description": "Read new local sessions after this Unix timestamp in milliseconds"},
                        "include_chats": {"type": "boolean", "description": "Include chats if they are not already covered by another source"},
                        "exclude_workspaces": {"type": "array", "items": {"type": "string"}, "description": "Workspace directories already covered by another source"}
                    },
                    "required": ["folder"],
                    "oneOf": [
                        {"required": ["history"]},
                        {"required": ["created_after_ms"]}
                    ],
                    "additionalProperties": false
                }),
            )
        } else {
            (
                "jsonl-sessions",
                "JSONL sessions",
                "Visible text messages in per-session JSONL files within the selected storage folder.",
                vec![
                    "projects/<workspace>/<session>.jsonl under the selected folder".into(),
                    "projects/cloud/user-<session>/<session>.jsonl under the selected folder"
                        .into(),
                ],
                mapped_config(),
            )
        };
        Manifest {
            protocol: PROTOCOL,
            name: name.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: title.into(),
            reads: reads.into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                paths,
                ..Needs::default()
            },
            kinds: if self.local {
                vec![kind_spec(Kind::Message), kind_spec(Kind::Document)]
            } else {
                vec![kind_spec(Kind::Message)]
            },
            suggests: Suggests {
                profile: Some("Sessions".into()),
                ..Suggests::default()
            },
            config,
            backfill: true,
            follow: true,
            since: false,
        }
    }

    fn check(&self, config: &Value) -> Result<(), String> {
        let source = self.source(config)?;
        if source
            .local
            .as_ref()
            .is_some_and(|scope| scope.created_after_ms.is_some())
        {
            fs::symlink_metadata(&source.projects)
                .and_then(|metadata| metadata.created())
                .map_err(|_| "local session storage must support creation times")?;
        }
        match projects_directory(&source.projects) {
            Ok(_) => Ok(()),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && source.all_history()
                    && documents::has_root(&source.projects) =>
            {
                Ok(())
            }
            Err(_) => Err("the folder has no readable projects directory".into()),
        }
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let source = self.source(&call.config).map_err(Error::config)?;
        let mut cursor = FileCursor::decode(call.cursor.as_deref()).map_err(Error::cursor)?;
        let watch = call.follow.then(|| {
            let mut targets = Vec::new();
            if source
                .local
                .as_ref()
                .is_none_or(|scope| scope.include_chats)
            {
                targets.push((source.projects.clone(), true));
            }
            if source.all_history() {
                targets.extend(documents::watch_targets(&source.projects));
                if let Some(root) = source.projects.parent() {
                    targets.push((root.to_owned(), false));
                }
            }
            Watch::new(&targets)
        });
        let mut first = true;
        let mut previous_more = false;
        loop {
            let before = call.written();
            let more = pass(call, &source, &mut cursor)?;
            if first || more || previous_more || call.written() != before {
                let encoded = cursor.encode(MAX_CURSOR_CHARS).map_err(Error::cursor)?;
                call.cursor(&encoded, more)?;
            }
            first = false;
            previous_more = more;
            let Some(watch) = &watch else {
                return Ok(());
            };
            if more && !call.stopping() {
                continue;
            }
            let next_scan = Instant::now() + Duration::from_secs(10);
            loop {
                let Some(changes) = watch.wait(call, Duration::from_secs(1)) else {
                    return Ok(());
                };
                if !watch.working()
                    || changes.rescan
                    || !changes.paths.is_empty()
                    || Instant::now() >= next_scan
                {
                    break;
                }
            }
        }
    }
}

fn kind_spec(kind: Kind) -> KindSpec {
    KindSpec {
        kind,
        durable: false,
        schema: None,
    }
}

fn mapped_config() -> Value {
    json!({
        "type": "object",
        "properties": {
            "folder": {"type": "string", "description": "Absolute session storage path"},
            "only_mapped": {"type": "boolean", "description": "Read only the workspaces explicitly named in workspaces"},
            "workspaces": {
                "type": "object",
                "description": "Optional place and repository metadata by directory under projects",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "place": {"type": "string"},
                        "project": {"type": "string"}
                    },
                    "additionalProperties": false
                }
            }
        },
        "required": ["folder"],
        "additionalProperties": false
    })
}

struct Source {
    projects: PathBuf,
    workspaces: BTreeMap<String, Workspace>,
    restrict: bool,
    local: Option<LocalScope>,
}

impl Source {
    fn all_history(&self) -> bool {
        self.local
            .as_ref()
            .is_some_and(|scope| scope.created_after_ms.is_none())
    }
}

impl Sessions {
    fn source(&self, config: &Value) -> Result<Source, String> {
        let projects = projects(config)?;
        if self.local {
            return Ok(Source {
                projects,
                workspaces: BTreeMap::new(),
                restrict: false,
                local: Some(LocalScope::from_config(config)?),
            });
        }
        let workspaces = workspaces(config)?;
        let restrict = only_mapped(config)?;
        if restrict && workspaces.is_empty() {
            return Err("only_mapped requires at least one workspace".into());
        }
        Ok(Source {
            projects,
            workspaces,
            restrict,
            local: None,
        })
    }
}

pub fn run() {
    routing::dispatch();
    timneh_adapter_kit::run(Sessions { local: false });
}

pub fn run_local() {
    routing::dispatch();
    timneh_adapter_kit::run(Sessions { local: true });
}
