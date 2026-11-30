//! Reading one session file from a position and writing what it holds.

use std::fs::File;

use timneh_adapter_kit::filecursor::FileState;
use timneh_adapter_kit::lines::{self as kitlines, Lines, Resume};
use timneh_adapter_kit::{
    Collect, Error, Kind, Projects, Record, Role, Sensitivity, Since, StartedBy, Thread, Value,
    hash, json, serde_json, since, time,
};

use crate::discover::SessionFile;
use crate::lines::{
    agent_words, in_progress, person_words, s, scheduled, title_from, tool_failed, when,
};
use crate::state::{Deferred, FileExtra, MAX_DEFERRED, MAX_PENDING, Pending, Ready};

/// How far a description of a thread reads every line; beyond it, only
/// title lines.
const HEAD_LIMIT: u64 = 16 << 20;

/// The program that held the sessions.
const CLIENT: &str = "workbuddy";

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

pub enum Outcome {
    /// Read to the last complete line.
    End(FileState),
    /// Stopped by the limit or the stop signal.
    Stopped(FileState),
}

/// The text of an `ai-title` line.
fn title_text(v: &Value) -> Option<String> {
    let t = s(v, "aiTitle").or_else(|| s(v, "title"))?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

pub struct FileReader<'a> {
    file: &'a SessionFile,
    settings: &'a Settings,
    projects: &'a Projects,
    pub extra: FileExtra,
    /// The file changed before `since`: read it for its state only.
    pub quiet: bool,
    /// The time of the last line read that had one.
    last_time: Option<String>,
    /// The offset after the line being read.
    pos: u64,
    /// Read again from an agent's message that was still being written:
    /// before this offset, only such messages (by id hash) are read.
    pub replay: Option<(u64, Vec<String>)>,
    pub bad_lines: u64,
}

impl<'a> FileReader<'a> {
    pub fn new(
        file: &'a SessionFile,
        settings: &'a Settings,
        projects: &'a Projects,
        extra: FileExtra,
    ) -> Self {
        FileReader {
            last_time: extra.last_time.clone(),
            file,
            settings,
            projects,
            extra,
            quiet: false,
            pos: 0,
            replay: None,
            bad_lines: 0,
        }
    }

    /// True when line `v`, starting at `start`, was read before: it lies
    /// before the end of a replay and is not a message deferred then.
    fn replayed(&mut self, v: &Value, start: u64) -> bool {
        let Some((end, ids)) = &self.replay else {
            return false;
        };
        if start >= *end {
            self.replay = None;
            return false;
        }
        let deferred = s(v, "type") == Some("message")
            && s(v, "id").is_some_and(|id| ids.contains(&hash::short(id.as_bytes())));
        !deferred
    }

    fn session(&self) -> &str {
        &self.file.session
    }

    /// True when an item at `at` is left out: the file changed before
    /// `since`, or the item occurred before it. An item without a time of
    /// its own counts at the time of the last line that had one.
    fn skipped(&self, at: Option<&str>) -> bool {
        self.quiet || since::skips(self.settings.since, at.or(self.last_time.as_deref()))
    }

    /// The session's thread as the lines before `upto` describe it: begun
    /// at the first time, in the first working directory, by whoever said
    /// the first thing, named by the last generated title or else by the
    /// person's first words.
    fn describe(&self, upto: u64) -> Thread {
        let mut started_at: Option<String> = None;
        let mut place: Option<String> = None;
        let mut started_by: Option<StartedBy> = None;
        let mut first: Option<String> = None;
        let mut title: Option<String> = None;
        if let Ok(f) = File::open(&self.file.path) {
            let mut lines = Lines::new(f, 0, Vec::new());
            let mut buf = Vec::new();
            while let Ok(Some(start)) = lines.next_line(&mut buf) {
                if start >= upto {
                    break;
                }
                let known = started_at.is_some()
                    && place.is_some()
                    && started_by.is_some()
                    && first.is_some();
                if (known || start > HEAD_LIMIT) && !contains(&buf, b"ai-title") {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
                    continue;
                };
                if started_at.is_none() {
                    started_at = when(&v);
                }
                if place.is_none() {
                    place = s(&v, "cwd").map(str::to_string);
                }
                match s(&v, "type") {
                    Some("message") => {
                        let words = person_words(&v);
                        if started_by.is_none() {
                            started_by = match s(&v, "role") {
                                Some("user") if scheduled(&v) => Some(StartedBy::System),
                                Some("user") => words.as_ref().map(|_| StartedBy::Person),
                                Some("assistant") => agent_words(&v).map(|_| StartedBy::Agent),
                                _ => None,
                            };
                        }
                        if first.is_none() {
                            first = words;
                        }
                    }
                    Some("ai-title")
                        if s(&v, "sessionId").is_none_or(|id| id == self.session()) =>
                    {
                        if let Some(t) = title_text(&v) {
                            title = Some(t);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut t = Thread::new(self.session(), started_by.unwrap_or(StartedBy::Person));
        t.title = title.or_else(|| first.as_deref().and_then(title_from));
        t.project = place.as_deref().and_then(|p| self.projects.of_folder(p));
        t.place = place;
        t.started_at = started_at;
        t.client = Some(CLIENT.into());
        t
    }

    /// Writes the thread line as the lines read so far describe it.
    fn thread_line(&mut self, call: &mut Collect) -> Result<(), Error> {
        let t = self.describe(self.pos);
        call.thread(&t)?;
        Ok(())
    }

    /// Writes the thread line unless this call has written it. A node
    /// refuses records of a thread it does not hold, and the node this call
    /// uploads to may never have seen the thread, so every call writes it
    /// once before the first record of the thread.
    fn ensure_thread(&mut self, call: &mut Collect) -> Result<(), Error> {
        if call.thread_written(self.session()) {
            return Ok(());
        }
        self.thread_line(call)
    }

    fn message(
        &mut self,
        call: &mut Collect,
        v: &Value,
        seq: i64,
        at: Option<String>,
        before: (u64, String),
    ) -> Result<(), Error> {
        if in_progress(v) {
            // Read again once the file changes.
            let Some(id) = s(v, "id") else {
                return Ok(());
            };
            let h = hash::short(id.as_bytes());
            let d = self.extra.deferred.get_or_insert_with(|| Deferred {
                offset: before.0,
                tail: before.1,
                mtime_ms: self.file.mtime_ms,
                ids: Vec::new(),
            });
            if !d.ids.contains(&h) && d.ids.len() < MAX_DEFERRED {
                d.ids.push(h);
            }
            return Ok(());
        }
        let (role, words) = match s(v, "role") {
            Some("user") => (Role::Person, person_words(v)),
            Some("assistant") => (Role::Agent, agent_words(v)),
            _ => return Ok(()),
        };
        let (Some(text), Some(id)) = (words, s(v, "id").filter(|i| !i.is_empty())) else {
            return Ok(());
        };
        if self.skipped(at.as_deref()) {
            return Ok(());
        }
        self.ensure_thread(call)?;
        let key = format!("{}:{id}", self.session());
        let mut rec = Record::message(key, role, text)
            .thread(self.session())
            .seq(seq)
            .sensitivity(Sensitivity::Normal);
        rec.occurred_at = at;
        call.record(rec)?;
        Ok(())
    }

    fn tool_call(&mut self, v: &Value, seq: i64, at: Option<String>) {
        let (Some(id), Some(call_id), Some(name)) = (s(v, "id"), s(v, "callId"), s(v, "name"))
        else {
            return;
        };
        let known = self.extra.pending.iter().any(|p| p.call_id == call_id)
            || self.extra.ready.iter().any(|r| r.call.call_id == call_id);
        // Before `since`: neither its words nor its tool calls.
        if known || self.skipped(at.as_deref()) {
            return;
        }
        self.extra.pending.push(Pending {
            call_id: call_id.to_string(),
            key: format!("{}:{id}", self.session()),
            name: name.to_string(),
            seq,
            at,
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

    fn tool_result(&mut self, v: &Value, at: Option<String>) {
        let Some(call_id) = s(v, "callId") else {
            return;
        };
        if let Some(i) = self.extra.pending.iter().position(|p| p.call_id == call_id) {
            let call = self.extra.pending.remove(i);
            let outcome = if tool_failed(v) { "error" } else { "ok" };
            self.extra.ready.push(Ready {
                call,
                ends_at: at,
                outcome,
            });
        }
    }

    fn title(
        &mut self,
        call: &mut Collect,
        v: &Value,
        seq: i64,
        at: Option<String>,
    ) -> Result<(), Error> {
        if s(v, "sessionId").is_some_and(|id| id != self.session()) {
            return Ok(());
        }
        let Some(text) = title_text(v) else {
            return Ok(());
        };
        let h = hash::short(text.as_bytes());
        if self.extra.title.as_deref() == Some(h.as_str()) {
            return Ok(());
        }
        self.extra.title = Some(h.clone());
        if self.skipped(at.as_deref()) {
            // Given before `since`: no record, but the thread line written
            // for a later record carries the title.
            return Ok(());
        }
        // The thread as described up to this line has the new title.
        self.thread_line(call)?;
        let mut rec = Record::new(format!("{}:title:{h}", self.session()), Kind::Event)
            .thread(self.session())
            .seq(seq)
            .text(text)
            .data(json!({"title": "generated"}))
            .sensitivity(Sensitivity::Normal);
        rec.occurred_at = at.or_else(|| self.last_time.clone());
        call.record(rec)?;
        Ok(())
    }

    fn line(
        &mut self,
        call: &mut Collect,
        v: &Value,
        start: u64,
        before: (u64, String),
    ) -> Result<(), Error> {
        if self.replayed(v, start) {
            return Ok(());
        }
        let at = when(v);
        if let Some(t) = &at {
            self.extra.last_time = Some(t.clone());
            self.last_time = Some(t.clone());
        }
        if self.settings.excluded(s(v, "cwd")) {
            return Ok(());
        }
        let seq = start as i64;
        match s(v, "type") {
            Some("message") => self.message(call, v, seq, at, before),
            Some("function_call") => {
                self.tool_call(v, seq, at);
                Ok(())
            }
            Some("function_call_result") => {
                self.tool_result(v, at);
                Ok(())
            }
            Some("ai-title") => self.title(call, v, seq, at),
            _ => Ok(()),
        }
    }

    /// Writes ready activities while the limit allows.
    pub fn drain(&mut self, call: &mut Collect) -> Result<(), Error> {
        while !self.extra.ready.is_empty() && !call.full() {
            let r = self.extra.ready.remove(0);
            // Its call may have been read in an earlier call.
            self.ensure_thread(call)?;
            let mut data = json!({"tool": r.call.name, "outcome": r.outcome});
            let start = r.call.at.as_deref().and_then(time::parse_rfc3339_ms);
            let end = r.ends_at.as_deref().and_then(time::parse_rfc3339_ms);
            if let (Some(a), Some(b)) = (start, end)
                && b >= a
            {
                data["duration_ms"] = json!(b - a);
            }
            let mut rec = Record::new(r.call.key, Kind::Activity)
                .thread(self.session())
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
                self.replay = None;
                match kitlines::open_at(&self.file.path, 0, "").map_err(|_| unreadable())? {
                    Resume::Continue(r) => r,
                    Resume::Restart => return Err(unreadable()),
                }
            }
        };
        self.pos = reader.pos();
        self.drain(call)?;
        let mut buf = Vec::new();
        loop {
            if call.stopping() || call.full() {
                return Ok(Outcome::Stopped(self.state(&reader)));
            }
            let before = (reader.pos(), reader.tail());
            let Some(start) = reader.next_line(&mut buf).map_err(|_| unreadable())? else {
                break;
            };
            self.pos = reader.pos();
            match serde_json::from_slice::<Value>(&buf) {
                Ok(v) => self.line(call, &v, start, before)?,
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
