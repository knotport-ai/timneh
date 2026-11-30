//! Reading one rollout from a position and writing what it holds.

use std::collections::HashMap;
use std::io::Read;

use timneh_adapter_kit::filecursor::FileState;
use timneh_adapter_kit::lines::{self, Lines, Resume};
use timneh_adapter_kit::{
    Collect, Error, Kind, Projects, Record, Role, Sensitivity, Since, StartedBy, Thread, Value,
    json, normal_project, serde_json, since, time,
};

use crate::discover::Rollout;
use crate::words::{activity_data, agent_message_text, agent_text, typed_words};

/// Who a thread's own messages come from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Origin {
    /// Started by the person; its user messages are the person's words.
    Person,
    /// Started by another agent; its user messages are that agent's words.
    Agent,
    /// An automatic reviewer or other internal thread.
    System,
}

/// What the first line of a rollout says about its thread.
#[derive(Debug, Clone)]
pub struct Meta {
    pub id: String,
    pub started_at: Option<String>,
    pub cwd: Option<String>,
    /// The repository address the session recorded itself, if any.
    pub repository: Option<String>,
    pub client: Option<String>,
    pub origin: Origin,
    pub parent: Option<String>,
    pub nickname: Option<String>,
    /// Lines below this ordinal are copies of the parent's lines.
    pub skip_below: Option<i64>,
    pub paginated: bool,
}

fn st(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn meta_of(line: &Value) -> Option<Meta> {
    if line.get("type").and_then(Value::as_str) != Some("session_meta") {
        return None;
    }
    let p = line.get("payload")?;
    let source = p.get("source").unwrap_or(&Value::Null);
    let thread_source = p.get("thread_source").and_then(Value::as_str).unwrap_or("");
    let sub = source.get("subagent");
    let spawn = sub.and_then(|s| s.get("thread_spawn"));
    let origin = if source.get("internal").is_some()
        || sub.is_some_and(|s| s.is_string() || s.get("other").is_some())
        || matches!(thread_source, "guardian_review" | "memory_consolidation")
    {
        Origin::System
    } else if spawn.is_some() || matches!(thread_source, "subagent" | "agent_created_thread") {
        Origin::Agent
    } else {
        Origin::Person
    };
    let parent = spawn
        .and_then(|s| st(s, "parent_thread_id"))
        .or_else(|| st(p, "parent_thread_id"))
        .or_else(|| st(p, "forked_from_id"));
    let nickname = st(p, "agent_nickname").or_else(|| spawn.and_then(|s| st(s, "agent_nickname")));
    let started_at = st(p, "timestamp")
        .or_else(|| st(line, "timestamp"))
        .and_then(|t| time::normalize(&t));
    Some(Meta {
        id: st(p, "id")?,
        started_at,
        cwd: st(p, "cwd"),
        repository: p.get("git").and_then(|g| st(g, "repository_url")),
        client: st(p, "originator"),
        origin,
        parent,
        nickname,
        skip_below: p
            .get("subagent_history_start_ordinal")
            .and_then(Value::as_i64),
        paginated: p.get("history_mode").and_then(Value::as_str) == Some("paginated"),
    })
}

/// The meta of a rollout, from its first line.
pub fn read_meta(r: &Rollout) -> Option<Meta> {
    let mut l = Lines::new(r.open().ok()?, 0, Vec::new());
    let mut buf = Vec::new();
    l.next_line(&mut buf).ok()??;
    meta_of(&serde_json::from_slice(&buf).ok()?)
}

pub struct Settings {
    pub children: bool,
    pub system: bool,
    pub exclude: Vec<String>,
    /// Where the source started, when it started with `since`.
    pub since: Option<Since>,
}

impl Settings {
    pub fn includes(&self, m: &Meta) -> bool {
        let place_ok = match &m.cwd {
            None => true,
            Some(p) => !self.exclude.iter().any(|e| {
                let e = e.trim_end_matches('/');
                p == e || p.strip_prefix(e).is_some_and(|r| r.starts_with('/'))
            }),
        };
        place_ok
            && match m.origin {
                Origin::Person => true,
                Origin::Agent => self.children,
                Origin::System => self.system,
            }
    }
}

/// The project of a thread: the repository address the session recorded,
/// else the remote of the repository its working folder is in.
pub fn project_of(meta: &Meta, projects: &Projects) -> Option<String> {
    meta.repository
        .as_deref()
        .and_then(normal_project)
        .or_else(|| meta.cwd.as_deref().and_then(|c| projects.of_folder(c)))
}

/// The thread line for `meta`, with the best title known.
pub fn thread_of(
    meta: &Meta,
    projects: &Projects,
    name: Option<&str>,
    first: Option<&str>,
) -> Thread {
    let started_by = match meta.origin {
        Origin::Person => StartedBy::Person,
        Origin::Agent => StartedBy::Agent,
        Origin::System => StartedBy::System,
    };
    let mut t = Thread::new(&meta.id, started_by);
    t.title = name
        .map(str::to_string)
        .or_else(|| meta.nickname.clone())
        .or_else(|| {
            if meta.origin == Origin::System {
                None
            } else {
                first.and_then(title_from)
            }
        });
    t.place = meta.cwd.clone();
    t.project = project_of(meta, projects);
    t.client = meta.client.clone();
    t.parent = meta.parent.clone().filter(|p| *p != meta.id);
    t.started_at = meta.started_at.clone();
    t
}

/// The start of a text, for a title: its first line, at most 80 characters.
pub fn title_from(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('…');
    }
    Some(t)
}

pub enum Outcome {
    End(FileState),
    Stopped(FileState),
}

pub struct RolloutReader<'a> {
    rollout: &'a Rollout,
    names: &'a HashMap<String, String>,
    settings: &'a Settings,
    projects: &'a Projects,
    /// The rollout changed before `since`: read it for its position only.
    pub quiet: bool,
    pub bad_lines: u64,
}

fn ms_time(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_i64)
        .filter(|ms| *ms > 0)
        .map(time::rfc3339_ms)
}

impl<'a> RolloutReader<'a> {
    pub fn new(
        rollout: &'a Rollout,
        names: &'a HashMap<String, String>,
        settings: &'a Settings,
        projects: &'a Projects,
    ) -> Self {
        RolloutReader {
            rollout,
            names,
            settings,
            projects,
            quiet: false,
            bad_lines: 0,
        }
    }

    fn open_at(&self, state: &FileState) -> Result<Lines<Box<dyn Read>>, Error> {
        let fail = |_| Error::source("a rollout cannot be read");
        let resumed = if self.rollout.compressed {
            lines::skip_at(
                self.rollout.open().map_err(fail)?,
                state.offset,
                &state.tail,
            )
            .map_err(fail)?
        } else {
            match lines::open_at(&self.rollout.path, state.offset, &state.tail).map_err(fail)? {
                Resume::Continue(l) => Resume::Continue(l.boxed()),
                Resume::Restart => Resume::Restart,
            }
        };
        match resumed {
            Resume::Continue(l) => Ok(l),
            // Shorter or rewritten: read it again; keys repeat, nothing is lost.
            Resume::Restart => Ok(Lines::new(
                self.rollout.open().map_err(fail)?,
                0,
                Vec::new(),
            )),
        }
    }

    /// Reads from `state` to the last complete line, or until the limit or
    /// the stop signal.
    pub fn read(&mut self, call: &mut Collect, state: FileState) -> Result<Outcome, Error> {
        let Some(meta) = read_meta(self.rollout) else {
            // No complete first line yet.
            return Ok(Outcome::End(FileState::start()));
        };
        if !self.settings.includes(&meta) {
            return Ok(Outcome::End(FileState {
                extra: json!({"x": 1}),
                ..FileState::start()
            }));
        }
        let mut reader = self.open_at(&state)?;
        let resumed = reader.pos() > 0;
        // One thread line in every call for each thread it writes records
        // of: a call may upload to a node that never saw the thread.
        let mut sent = call.thread_written(&meta.id);
        let mut titled = resumed && state.extra.get("f").is_some();
        let name = self.names.get(&meta.id).map(String::as_str);
        if name.is_some() || meta.nickname.is_some() {
            titled |= !resumed;
        }
        let since = self.settings.since;
        // A thread without records yet is written from its first line
        // unless it began before `since`.
        let announce = !resumed && !self.quiet && !since::skips(since, meta.started_at.as_deref());
        // The first words of the thread, when they were left out by `since`.
        let mut held_first: Option<String> = None;
        let mut last_time: Option<String> = None;
        let mut buf = Vec::new();
        let finish = |reader: &Lines<Box<dyn Read>>, titled: bool| FileState {
            offset: reader.pos(),
            tail: reader.tail(),
            complete: false,
            extra: if titled { json!({"f": 1}) } else { Value::Null },
        };
        loop {
            if call.stopping() || call.full() {
                if !sent && announce {
                    call.thread(&thread_of(&meta, self.projects, name, None))?;
                }
                return Ok(Outcome::Stopped(finish(&reader, titled)));
            }
            let Some(start) = reader
                .next_line(&mut buf)
                .map_err(|_| Error::source("a rollout cannot be read"))?
            else {
                break;
            };
            let v: Value = match serde_json::from_slice(&buf) {
                Ok(v) => v,
                Err(_) => {
                    self.bad_lines += 1;
                    continue;
                }
            };
            if let Some(t) = v
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(time::normalize)
            {
                last_time = Some(t);
            }
            let Some(rec) = self.record(&meta, &v, start) else {
                continue;
            };
            // The first words of the thread can name it.
            let first = (rec.kind == Kind::Message
                && matches!(rec.role, Some(Role::Person | Role::Peer)))
            .then(|| rec.text.clone())
            .flatten();
            let at = rec.occurred_at.as_deref().or(last_time.as_deref());
            if self.quiet || since::skips(since, at) {
                if held_first.is_none() {
                    held_first = first;
                }
                continue;
            }
            let first = held_first.clone().or(first);
            if !sent || (!titled && first.is_some()) {
                // A title already given is not named again from later words.
                let words = if titled { None } else { first.as_deref() };
                let t = thread_of(&meta, self.projects, name, words);
                titled |= t.title.is_some();
                call.thread(&t)?;
                sent = true;
            }
            call.record(rec)?;
        }
        if !sent && announce {
            call.thread(&thread_of(&meta, self.projects, name, None))?;
        }
        Ok(Outcome::End(finish(&reader, titled)))
    }

    /// The record a line gives, if any.
    fn record(&self, meta: &Meta, v: &Value, start: u64) -> Option<Record> {
        let ty = v.get("type")?.as_str()?;
        let p = v.get("payload")?;
        let ordinal = v.get("ordinal").and_then(Value::as_i64);
        if let (Some(o), Some(below)) = (ordinal, meta.skip_below)
            && o < below
        {
            return None;
        }
        let line_time = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(time::normalize);
        let thread = meta.id.as_str();
        let person_role = match meta.origin {
            Origin::Person => Role::Person,
            Origin::Agent => Role::Peer,
            Origin::System => Role::System,
        };
        if !meta.paginated {
            // Older rollouts: the visible text is in events of their own.
            let seq = start as i64;
            let key = format!("{thread}:b{start}");
            let msg = p.get("message").and_then(Value::as_str);
            let mut rec = match (ty, p.get("type").and_then(Value::as_str)) {
                ("event_msg", Some("user_message")) => {
                    let text = typed_words(&json!([{"type": "text", "text": msg?}])).text?;
                    Record::message(key, person_role, text)
                }
                ("event_msg", Some("agent_message")) => {
                    Record::message(key, Role::Agent, msg.filter(|m| !m.trim().is_empty())?)
                }
                _ => return None,
            };
            rec = rec.thread(thread).seq(seq).sensitivity(Sensitivity::Normal);
            rec.occurred_at = line_time;
            return Some(rec);
        }
        let seq = ordinal?;
        let mut rec = match (ty, p.get("type").and_then(Value::as_str)) {
            ("event_msg", Some("item_completed")) => {
                if p.get("thread_id")
                    .and_then(Value::as_str)
                    .is_some_and(|t| t != thread)
                {
                    return None;
                }
                let item = p.get("item")?;
                let id = item.get("id").and_then(Value::as_str)?;
                let turn = p.get("turn_id").and_then(Value::as_str).unwrap_or("-");
                let key = format!("{thread}:{turn}:{id}");
                let mut rec = match item.get("type")?.as_str()? {
                    "UserMessage" => {
                        let typed = typed_words(item.get("content")?);
                        let mut r = Record::message(key, person_role, typed.text?);
                        if typed.attachments > 0 {
                            r.data = Some(json!({"attachments": typed.attachments}));
                        }
                        r
                    }
                    "AgentMessage" => {
                        let mut r = Record::message(key, Role::Agent, agent_text(item)?);
                        if let Some(phase) = item.get("phase").and_then(Value::as_str) {
                            r.data = Some(json!({"phase": phase}));
                        }
                        r
                    }
                    "Plan" => {
                        let text = item
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|t| !t.trim().is_empty())?;
                        Record::message(key, Role::Agent, text).data(json!({"phase": "plan"}))
                    }
                    _ => {
                        let mut r = Record::new(key, Kind::Activity).data(activity_data(item)?);
                        r.ends_at = ms_time(p.get("completed_at_ms"));
                        r
                    }
                };
                rec.occurred_at = ms_time(p.get("started_at_ms")).or(line_time);
                rec
            }
            ("response_item", Some("agent_message")) => {
                let key = match p.get("id").and_then(Value::as_str) {
                    Some(id) => format!("{thread}:{id}"),
                    None => format!("{thread}:o{seq}"),
                };
                let mut r = Record::message(key, Role::Peer, agent_message_text(p)?);
                if let Some(a) = p.get("author").and_then(Value::as_str) {
                    r.participants = Some(vec![a.to_string()]);
                }
                r.occurred_at = line_time;
                r
            }
            ("compacted", _) => {
                let text = p
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|m| !m.trim().is_empty())?;
                let mut r =
                    Record::message(format!("{thread}:compacted:{seq}"), Role::System, text)
                        .sensitivity(Sensitivity::Sensitive);
                r.occurred_at = line_time;
                r
            }
            _ => return None,
        };
        rec.thread = Some(thread.to_string());
        rec.seq = Some(seq);
        if rec.sensitivity.is_none() {
            rec.sensitivity = Some(Sensitivity::Normal);
        }
        Some(rec)
    }
}
