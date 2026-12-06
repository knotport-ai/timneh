//! Reading one session file from a position and writing what it holds.

use std::collections::{HashMap, HashSet};
use std::fs::File;

use timneh_adapter_kit::filecursor::FileState;
use timneh_adapter_kit::lines::{self as kitlines, Lines, Resume};
use timneh_adapter_kit::title::title_from;
use timneh_adapter_kit::{
    Collect, Error, Kind, Projects, Record, Role, Sensitivity, Since, StartedBy, Thread, Value,
    hash, json, serde_json, since, time,
};

use crate::discover::{FileKind, SessionFile};
use crate::lines::{UserLine, classify_user, when, words};
use crate::side;
use crate::state::{FileExtra, MAX_PENDING, Pending, Ready};

/// How far a search for a thread's first lines reads into a file.
const HEAD_LIMIT: u64 = 16 << 20;

pub struct Settings {
    pub exclude: Vec<String>,
    /// Where the source started, when it started with `since`.
    pub since: Option<Since>,
}

impl Settings {
    pub fn excluded(&self, place: Option<&str>) -> bool {
        let Some(p) = place else { return false };
        self.exclude.iter().any(|e| {
            let e = e.trim_end_matches('/');
            p == e || p.strip_prefix(e).is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// Title ranks: a name the person set wins over the agent's name, which
/// wins over a generated title, which wins over the first message.
const RANK_CUSTOM: u8 = 3;
const RANK_NAME: u8 = 2;
const RANK_GENERATED: u8 = 1;

pub struct FileReader<'a> {
    file: &'a SessionFile,
    settings: &'a Settings,
    /// Session ids that have a session file of their own here.
    sessions: &'a HashSet<String>,
    projects: &'a Projects,
    pub extra: FileExtra,
    depths: HashMap<String, i64>,
    last_depth: Option<i64>,
    /// Threads written in this pass, with their title rank.
    threads: HashMap<String, (Thread, u8)>,
    meta: Option<Value>,
    labels: HashMap<String, String>,
    /// The file changed before `since`: read it for its state only.
    pub quiet: bool,
    /// The time of the last line read that had one.
    last_time: Option<String>,
    /// Titles of the own thread left out by `since`, by thread: the
    /// thread line written later carries them.
    held_titles: HashMap<String, String>,
    /// The own thread as a side chat, once looked for.
    side: Option<Option<Thread>>,
    pub bad_lines: u64,
}

pub enum Outcome {
    /// Read to the last complete line.
    End(FileState),
    /// Stopped by the limit or the stop signal.
    Stopped(FileState),
}

fn s<'v>(v: &'v Value, k: &str) -> Option<&'v str> {
    v.get(k).and_then(Value::as_str)
}

impl<'a> FileReader<'a> {
    pub fn new(
        file: &'a SessionFile,
        settings: &'a Settings,
        sessions: &'a HashSet<String>,
        projects: &'a Projects,
        extra: FileExtra,
    ) -> Self {
        let last_time = extra.last_time.clone();
        FileReader {
            sessions,
            projects,
            meta: file.meta(),
            file,
            settings,
            extra,
            depths: HashMap::new(),
            last_depth: None,
            threads: HashMap::new(),
            labels: HashMap::new(),
            quiet: false,
            last_time,
            held_titles: HashMap::new(),
            side: None,
            bad_lines: 0,
        }
    }

    /// True when an item at `at` is left out: the file changed before
    /// `since`, or the item occurred before it. An item without a time of
    /// its own counts at the time of the last line that had one.
    fn skipped(&self, at: Option<&str>) -> bool {
        self.quiet || since::skips(self.settings.since, at.or(self.last_time.as_deref()))
    }

    fn thread_of(&self, v: &Value) -> String {
        let session = s(v, "sessionId").unwrap_or(&self.file.session);
        match &self.file.kind {
            FileKind::Main => session.to_string(),
            FileKind::Sub { agent } => format!("{session}/{}", s(v, "agentId").unwrap_or(agent)),
            FileKind::Workflow => format!("{session}/{}", s(v, "agentId").unwrap_or("workflow")),
        }
    }

    fn depth(&mut self, v: &Value) -> i64 {
        let parent = s(v, "parentUuid").or_else(|| s(v, "logicalParentUuid"));
        let d = match parent {
            None => 0,
            Some(p) => match self
                .depths
                .get(p)
                .copied()
                .or_else(|| self.extra.depth_of(p))
            {
                Some(d) => d + 1,
                // The parent was read in an earlier run and is no longer
                // remembered: continue from the last known depth.
                None => self.last_depth.unwrap_or_else(|| self.extra.last_depth()) + 1,
            },
        };
        if let Some(u) = s(v, "uuid") {
            self.depths.insert(u.to_string(), d);
            self.extra.note_depth(u, d);
        }
        self.last_depth = Some(d);
        d
    }

    fn current_seq(&self) -> i64 {
        self.last_depth
            .unwrap_or_else(|| self.extra.last_depth())
            .max(0)
    }

    /// The thread as first seen from line `v`; `starter` is what began it.
    fn new_thread(
        &self,
        key: &str,
        v: &Value,
        starter: Option<Role>,
        first: Option<&str>,
        labels: &HashMap<String, String>,
    ) -> (Thread, u8) {
        let own = self.file.own_thread().as_deref() == Some(key);
        let foreign = matches!(self.file.kind, FileKind::Main) && !own;
        let started_by = match (&self.file.kind, starter) {
            (FileKind::Main, Some(Role::Peer)) if own => StartedBy::Agent,
            (FileKind::Main, _) => StartedBy::Person,
            _ => StartedBy::Agent,
        };
        let mut t = Thread::new(key, started_by);
        t.place = s(v, "cwd").map(str::to_string);
        t.project = t.place.as_deref().and_then(|p| self.projects.of_folder(p));
        t.started_at = when(v);
        t.client = Some(match s(v, "entrypoint") {
            Some(e) => format!("claude-code:{e}"),
            None => "claude-code".into(),
        });
        let mut rank = 0;
        match &self.file.kind {
            FileKind::Main => {}
            FileKind::Sub { .. } => {
                let meta = self.meta.as_ref();
                t.parent = Some(match meta.and_then(|m| s(m, "parentAgentId")) {
                    Some(p) => format!("{}/{p}", self.file.session),
                    None => self.file.session.clone(),
                });
                if let Some(d) = meta.and_then(|m| s(m, "description")).and_then(title_from) {
                    t.title = Some(d);
                    rank = RANK_NAME;
                }
            }
            FileKind::Workflow => {
                t.parent = Some(self.file.session.clone());
                let agent = key.rsplit('/').next().unwrap_or("");
                if let Some(l) = labels.get(agent).and_then(|l| title_from(l)) {
                    t.title = Some(l);
                    rank = RANK_NAME;
                }
            }
        }
        // A copied session's own name is in its own file; do not guess it.
        if t.title.is_none() && !foreign {
            t.title = first.and_then(title_from);
        }
        (t, rank)
    }

    /// Writes the thread line for `key` unless this call has written it.
    /// A node refuses records of a thread it does not hold, and the node
    /// this call uploads to may never have seen the thread (the device's
    /// collector can move to another node), so every call writes it once
    /// before the first record of the thread. `v` is the line that needs
    /// it; `None` for an activity whose call was read before.
    ///
    /// A thread this file wrote in an earlier call is written again as its
    /// first lines describe it, with the title it has now; so is a thread
    /// of a source that started with `since`, whose first lines may have
    /// been left out.
    fn ensure_thread(
        &mut self,
        call: &mut Collect,
        key: &str,
        v: Option<&Value>,
        starter: Option<Role>,
        first: Option<&str>,
    ) -> Result<(), Error> {
        if call.thread_written(key) {
            self.extra.add_thread(key);
            // Written for its title before any of its lines was found (a
            // long replayed start can hide them from `head`): the first
            // line that needs it says where and when it began.
            if let (Some(v), Some((t, rank))) = (v, self.threads.get(key))
                && t.place.is_none()
                && t.started_at.is_none()
                && t.parent.is_none()
            {
                let rank = *rank;
                let title = t.title.clone();
                let (mut full, _) = self.new_thread(key, v, starter, first, &self.labels);
                if title.is_some() {
                    full.title = title;
                }
                call.thread(&full)?;
                self.threads.insert(key.to_string(), (full, rank));
            }
            return Ok(());
        }
        // From its first lines also when `since` may have left them out.
        let again = self.extra.has_thread(key) || v.is_none() || self.settings.since.is_some();
        let built = if again { self.head(key) } else { None };
        let (mut t, mut rank) = match (built, v) {
            (Some(x), _) => x,
            (None, Some(v)) => self.new_thread(key, v, starter, first, &self.labels),
            (None, None) => (Thread::new(key, StartedBy::Person), 0),
        };
        if self.file.own_thread().as_deref() == Some(key) {
            match self.extra.title.clone() {
                Some((r, h)) => {
                    let now = t.title.as_deref().map(|x| hash::short(x.as_bytes()));
                    if now.as_deref() != Some(h.as_str()) {
                        // The title was changed after the first lines:
                        // send the current one, or none (the node keeps
                        // what it holds) when it cannot be found.
                        t.title = self
                            .held_titles
                            .get(key)
                            .filter(|x| hash::short(x.as_bytes()) == h)
                            .cloned()
                            .or_else(|| self.title_text(&h));
                        rank = r;
                    }
                }
                None => {
                    if let Some(title) = &t.title {
                        self.extra.title = Some((rank, hash::short(title.as_bytes())));
                    }
                }
            }
        }
        call.thread(&t)?;
        self.extra.add_thread(key);
        self.threads.insert(key.to_string(), (t, rank));
        Ok(())
    }

    /// The own session's title with hash `h`, from the title lines of the
    /// file.
    fn title_text(&self, h: &str) -> Option<String> {
        if !matches!(self.file.kind, FileKind::Main) {
            return None;
        }
        let f = File::open(&self.file.path).ok()?;
        let mut lines = Lines::new(f, 0, Vec::new());
        let mut buf = Vec::new();
        while let Ok(Some(_)) = lines.next_line(&mut buf) {
            let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
                continue;
            };
            let field = match s(&v, "type") {
                Some("custom-title") => "customTitle",
                Some("agent-name") => "agentName",
                Some("ai-title") => "aiTitle",
                _ => continue,
            };
            if s(&v, "sessionId").unwrap_or(&self.file.session) != self.file.session {
                continue;
            }
            let text = s(&v, field).or_else(|| s(&v, "title")).unwrap_or("").trim();
            if !text.is_empty() && hash::short(text.as_bytes()) == h {
                return Some(text.to_string());
            }
        }
        None
    }

    /// The thread as its first lines describe it, read again from the file.
    fn head(&self, key: &str) -> Option<(Thread, u8)> {
        let f = File::open(&self.file.path).ok()?;
        let mut lines = Lines::new(f, 0, Vec::new());
        let mut buf = Vec::new();
        let mut base: Option<Value> = None;
        // A workflow agent's label, from the lines before its own.
        let mut labels = self.labels.clone();
        while let Ok(Some(start)) = lines.next_line(&mut buf) {
            if start > HEAD_LIMIT {
                break;
            }
            let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
                continue;
            };
            if self.file.kind == FileKind::Workflow
                && s(&v, "type") == Some("started")
                && let (Some(agent), Some(label)) = (s(&v, "agentId"), s(&v, "label"))
            {
                labels
                    .entry(agent.to_string())
                    .or_insert_with(|| label.to_string());
            }
            if !matches!(s(&v, "type"), Some("user" | "assistant")) || self.thread_of(&v) != key {
                continue;
            }
            match classify_user(&v) {
                UserLine::Words(w) if s(&v, "type") == Some("user") => {
                    let b = base.take().unwrap_or(v);
                    return Some(self.new_thread(key, &b, Some(Role::Person), Some(&w), &labels));
                }
                UserLine::Peer { text, .. } => {
                    let b = base.take().unwrap_or(v);
                    return Some(self.new_thread(key, &b, Some(Role::Peer), Some(&text), &labels));
                }
                _ => {
                    if base.is_none() {
                        base = Some(v);
                    }
                }
            }
        }
        base.map(|b| self.new_thread(key, &b, None, None, &labels))
    }

    fn title_line(
        &mut self,
        call: &mut Collect,
        key: &str,
        rank: u8,
        text: &str,
    ) -> Result<(), Error> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        let own = self.file.own_thread().as_deref() == Some(key);
        let h = hash::short(text.as_bytes());
        let current = match self.threads.get(key) {
            Some((t, r)) => t.title.as_deref().map(|x| (*r, hash::short(x.as_bytes()))),
            None if own => self.extra.title.clone(),
            None => None,
        };
        if let Some((r, ch)) = &current
            && (*r > rank || (*r == rank && *ch == h))
        {
            return Ok(());
        }
        if self.skipped(None) {
            // Given before `since`: no record, but the thread line written
            // for a later record carries the title.
            if own {
                self.extra.title = Some((rank, h));
                self.held_titles.insert(key.to_string(), text.to_string());
            }
            return Ok(());
        }
        if call.full() {
            return Ok(());
        }
        let (mut t, _) = match self.threads.get(key) {
            Some(x) => x.clone(),
            None => match self.side_thread(key) {
                Some(t) => (t, 0),
                None => match self.head(key) {
                    Some(x) => x,
                    None => (Thread::new(key, StartedBy::Person), 0),
                },
            },
        };
        if self.settings.excluded(t.place.as_deref()) {
            return Ok(());
        }
        t.title = Some(text.to_string());
        call.thread(&t)?;
        self.extra.add_thread(key);
        if own {
            self.extra.title = Some((rank, h.clone()));
        }
        self.threads.insert(key.to_string(), (t, rank));
        let source = match rank {
            RANK_CUSTOM => "custom",
            RANK_NAME => "name",
            _ => "generated",
        };
        let mut rec = Record::new(format!("{key}:title:{h}"), Kind::Event)
            .thread(key)
            .seq(self.current_seq())
            .text(text)
            .data(json!({"title": source}))
            .sensitivity(Sensitivity::Normal);
        // Title lines carry no time: the title was given after the last
        // line that had one, the time `since` judged it by.
        rec.occurred_at = self.last_time.clone();
        call.record(rec)?;
        Ok(())
    }

    /// The own thread of this file when the file is a side chat's, looked
    /// for once.
    fn side_thread(&mut self, key: &str) -> Option<Thread> {
        if self.file.own_thread().as_deref() != Some(key) {
            return None;
        }
        if self.side.is_none() {
            let found = side::thread(self.file, self.projects, |v| self.writes_thread(v));
            self.side = Some(found);
        }
        self.side.clone().flatten()
    }

    /// A line copied from another session whose own file is still here:
    /// that file emits it, under its own thread.
    fn copied(&self, v: &Value) -> bool {
        matches!(self.file.kind, FileKind::Main)
            && s(v, "sessionId")
                .is_some_and(|id| id != self.file.session && self.sessions.contains(id))
    }

    /// True when reading line `v` writes a record, and with it its thread.
    fn writes_thread(&self, v: &Value) -> bool {
        let ty = s(v, "type");
        if !matches!(ty, Some("user" | "assistant"))
            || self.settings.excluded(s(v, "cwd"))
            || self.copied(v)
        {
            return false;
        }
        if ty == Some("user") {
            return s(v, "uuid").is_some_and(|u| !u.is_empty())
                && matches!(
                    classify_user(v),
                    UserLine::Words(_) | UserLine::Peer { .. } | UserLine::Summary(_)
                );
        }
        if v.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
            || s(v, "uuid").is_none()
        {
            return false;
        }
        let content = v.pointer("/message/content").unwrap_or(&Value::Null);
        let Value::Array(blocks) = content else {
            return false;
        };
        blocks.iter().any(|b| {
            s(b, "type") == Some("tool_use") && s(b, "id").is_some() && s(b, "name").is_some()
        }) || words(content).is_some()
    }

    /// The threads reading this file from its start writes, each with the
    /// working folder of the line that first writes it. The search ends at
    /// the file's own thread: lines copied from other sessions come first.
    pub fn held(&self) -> Vec<(String, Option<String>)> {
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        let Ok(f) = File::open(&self.file.path) else {
            return out;
        };
        let own = self.file.own_thread();
        let mut lines = Lines::new(f, 0, Vec::new());
        let mut buf = Vec::new();
        while let Ok(Some(_)) = lines.next_line(&mut buf) {
            let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
                continue;
            };
            if !self.writes_thread(&v) {
                continue;
            }
            let key = self.thread_of(&v);
            if out.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let last = own.as_deref() == Some(key.as_str());
            out.push((key, s(&v, "cwd").map(str::to_string)));
            if last {
                break;
            }
        }
        out
    }

    fn user_line(&mut self, call: &mut Collect, v: &Value) -> Result<(), Error> {
        let d = self.depth(v);
        let key = self.thread_of(v);
        if self.settings.excluded(s(v, "cwd")) || self.copied(v) {
            return Ok(());
        }
        let uuid = s(v, "uuid").unwrap_or_default().to_string();
        let at = when(v);
        let in_session = matches!(self.file.kind, FileKind::Main);
        let (role, text, from) = match classify_user(v) {
            UserLine::Results(results) => {
                for (id, failed) in results {
                    if let Some(i) = self.extra.pending.iter().position(|p| p.tool_use_id == id) {
                        let call = self.extra.pending.remove(i);
                        let outcome = if failed { "error" } else { "ok" };
                        self.extra.ready.push(Ready {
                            call,
                            ends_at: at.clone(),
                            outcome,
                        });
                    }
                }
                return Ok(());
            }
            UserLine::Words(w) if in_session => (Role::Person, w, None),
            UserLine::Words(w) => (Role::Peer, w, None),
            UserLine::Peer { text, from } => (Role::Peer, text, from),
            UserLine::Summary(w) => (Role::System, w, None),
            UserLine::Skip => return Ok(()),
        };
        if uuid.is_empty() || self.skipped(at.as_deref()) {
            return Ok(());
        }
        let starter = if role == Role::System {
            None
        } else {
            Some(role)
        };
        self.ensure_thread(call, &key, Some(v), starter, Some(&text))?;
        let mut rec = Record::message(uuid, role, text).thread(&key).seq(d);
        rec.occurred_at = at;
        rec.sensitivity = Some(if role == Role::System {
            Sensitivity::Sensitive
        } else {
            Sensitivity::Normal
        });
        if let Some(f) = from {
            rec.participants = Some(vec![f]);
        }
        call.record(rec)?;
        Ok(())
    }

    fn assistant_line(&mut self, call: &mut Collect, v: &Value) -> Result<(), Error> {
        let d = self.depth(v);
        let key = self.thread_of(v);
        if self.settings.excluded(s(v, "cwd"))
            || self.copied(v)
            || v.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
        {
            return Ok(());
        }
        let Some(uuid) = s(v, "uuid") else {
            return Ok(());
        };
        let at = when(v);
        if self.skipped(at.as_deref()) {
            // Before `since`: neither its words nor its tool calls.
            return Ok(());
        }
        let content = v.pointer("/message/content").unwrap_or(&Value::Null);
        let blocks: Vec<&Value> = match content {
            Value::Array(b) => b.iter().collect(),
            _ => Vec::new(),
        };
        let single = blocks.len() <= 1;
        for (i, b) in blocks.iter().enumerate() {
            if s(b, "type") != Some("tool_use") {
                continue;
            }
            let (Some(id), Some(name)) = (s(b, "id"), s(b, "name")) else {
                continue;
            };
            self.ensure_thread(call, &key, Some(v), None, None)?;
            let k = if single {
                uuid.to_string()
            } else {
                format!("{uuid}:{i}")
            };
            self.extra.pending.push(Pending {
                tool_use_id: id.to_string(),
                key: k,
                thread: key.clone(),
                name: name.to_string(),
                seq: d,
                at: at.clone(),
            });
            if self.extra.pending.len() > MAX_PENDING {
                let call = self.extra.pending.remove(0);
                self.extra.ready.push(Ready {
                    call,
                    ends_at: None,
                    outcome: "no_result",
                });
            }
        }
        if let Some(text) = words(content).filter(|_| matches!(content, Value::Array(_))) {
            self.ensure_thread(call, &key, Some(v), None, None)?;
            let k = if single {
                uuid.to_string()
            } else {
                format!("{uuid}:text")
            };
            let mut rec = Record::message(k, Role::Agent, text).thread(&key).seq(d);
            rec.occurred_at = at;
            rec.sensitivity = Some(Sensitivity::Normal);
            call.record(rec)?;
        }
        Ok(())
    }

    /// Writes ready activities while the limit allows.
    pub fn drain(&mut self, call: &mut Collect) -> Result<(), Error> {
        while !self.extra.ready.is_empty() && !call.full() {
            let r = self.extra.ready.remove(0);
            // Its call may have been read in an earlier call.
            self.ensure_thread(call, &r.call.thread, None, None, None)?;
            let mut data = json!({"tool": r.call.name, "outcome": r.outcome});
            let start = r.call.at.as_deref().and_then(time::parse_rfc3339_ms);
            let end = r.ends_at.as_deref().and_then(time::parse_rfc3339_ms);
            if let (Some(a), Some(b)) = (start, end)
                && b >= a
            {
                data["duration_ms"] = json!(b - a);
            }
            let mut rec = Record::new(r.call.key, Kind::Activity)
                .thread(r.call.thread)
                .seq(r.call.seq)
                .data(data)
                .sensitivity(Sensitivity::Normal);
            rec.occurred_at = r.call.at;
            rec.ends_at = r.ends_at;
            call.record(rec)?;
        }
        Ok(())
    }

    /// Gives up on calls still waiting: they are written without an outcome.
    pub fn abandon_pending(&mut self) {
        for call in std::mem::take(&mut self.extra.pending) {
            self.extra.ready.push(Ready {
                call,
                ends_at: None,
                outcome: "no_result",
            });
        }
    }

    fn line(&mut self, call: &mut Collect, v: &Value) -> Result<(), Error> {
        if let Some(t) = when(v) {
            self.extra.last_time = Some(t.clone());
            self.last_time = Some(t);
        }
        match s(v, "type") {
            Some("user") => self.user_line(call, v),
            Some("assistant") => self.assistant_line(call, v),
            Some("system") | Some("attachment") => {
                self.depth(v);
                Ok(())
            }
            Some(t @ ("custom-title" | "agent-name" | "ai-title")) => {
                let (rank, field) = match t {
                    "custom-title" => (RANK_CUSTOM, "customTitle"),
                    "agent-name" => (RANK_NAME, "agentName"),
                    _ => (RANK_GENERATED, "aiTitle"),
                };
                let session = s(v, "sessionId").unwrap_or(&self.file.session).to_string();
                let text = s(v, field)
                    .or_else(|| s(v, "title"))
                    .unwrap_or("")
                    .to_string();
                // Only a session's own file names it.
                if matches!(self.file.kind, FileKind::Main) && session == self.file.session {
                    self.title_line(call, &session, rank, &text)?;
                }
                Ok(())
            }
            Some("started") if self.file.kind == FileKind::Workflow => {
                if let (Some(agent), Some(label)) = (s(v, "agentId"), s(v, "label")) {
                    self.labels.insert(agent.to_string(), label.to_string());
                    let key = format!("{}/{agent}", self.file.session);
                    if self.threads.contains_key(&key)
                        && let Some(t) = title_from(label)
                    {
                        self.title_line(call, &key, RANK_NAME, &t)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Reads from `state` to the last complete line, or until the limit or
    /// the stop signal.
    pub fn read(&mut self, call: &mut Collect, state: FileState) -> Result<Outcome, Error> {
        let unreadable = || Error::source("a session file cannot be read");
        let mut reader = match kitlines::open_at(&self.file.path, state.offset, &state.tail)
            .map_err(|_| unreadable())?
        {
            Resume::Continue(r) => r,
            Resume::Restart => {
                // Shorter or rewritten: read it again; keys repeat, so
                // nothing is lost and the node keeps one record per key.
                let ready = std::mem::take(&mut self.extra.ready);
                self.extra = FileExtra {
                    ready,
                    ..FileExtra::default()
                };
                self.last_time = None;
                match kitlines::open_at(&self.file.path, 0, "").map_err(|_| unreadable())? {
                    Resume::Continue(r) => r,
                    Resume::Restart => return Err(unreadable()),
                }
            }
        };
        self.drain(call)?;
        let mut buf = Vec::new();
        loop {
            if call.stopping() || call.full() {
                return Ok(Outcome::Stopped(self.state(&reader)));
            }
            if reader
                .next_line(&mut buf)
                .map_err(|_| unreadable())?
                .is_none()
            {
                break;
            }
            match serde_json::from_slice::<Value>(&buf) {
                Ok(v) => self.line(call, &v)?,
                Err(_) => self.bad_lines += 1,
            }
            self.drain(call)?;
        }
        Ok(Outcome::End(self.state(&reader)))
    }

    fn state<R: std::io::Read>(&self, reader: &Lines<R>) -> FileState {
        FileState {
            offset: reader.pos(),
            tail: reader.tail(),
            complete: false,
            extra: self.extra.encode(),
        }
    }
}
