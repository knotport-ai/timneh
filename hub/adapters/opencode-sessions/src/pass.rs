//! One pass over the database. In the older tables: the parts waiting for
//! their end, then the parts changed since the cursor. In the newer ones:
//! the turns waiting, then the turns changed. Last, the sessions changed in
//! either. A turn of the newer tables that the older `message` table also
//! holds is left out there: it is read from its parts.

use std::collections::HashMap;

use timneh_adapter_kit::filecursor::COLD_MS;
use timneh_adapter_kit::sqlite::{Store, Watermark};
use timneh_adapter_kit::{
    Collect, Error, Kind, Projects, Record, Role, Sensitivity, Since, StartedBy, Thread, json, log,
    time,
};

use crate::cursor::Cursor;
use crate::rows::{self, Message, NEW_SESSIONS, OLD_SESSIONS, Part, Session, Tables};
use crate::turns::{self, Turn};

/// Rows read in one read transaction.
const CHUNK: usize = 256;

pub struct Settings {
    pub children: bool,
    pub exclude: Vec<String>,
    pub since: Option<Since>,
}

impl Settings {
    fn excluded(&self, place: &str) -> bool {
        self.exclude.iter().any(|e| {
            let e = e.trim_end_matches('/');
            place == e
                || place
                    .strip_prefix(e)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// True when the session's records are read.
    fn includes(&self, s: &Session) -> bool {
        (self.children || s.parent.is_none()) && !self.excluded(&s.directory)
    }
}

/// The thread line of a session.
pub fn thread_of(s: &Session, projects: &Projects) -> Thread {
    let by = if s.parent.is_some() {
        StartedBy::Agent
    } else {
        StartedBy::Person
    };
    let mut t = Thread::new(&s.id, by);
    t.title = Some(s.title.trim().to_string()).filter(|x| !x.is_empty());
    t.place = Some(s.directory.clone()).filter(|d| !d.is_empty());
    t.project = t.place.as_deref().and_then(|p| projects.of_folder(p));
    t.client = Some("opencode".into());
    t.parent = s.parent.clone().filter(|p| *p != s.id);
    t.started_at = Some(time::rfc3339_ms(s.created));
    t
}

enum Decision {
    /// Nothing to write, now or later.
    Skip,
    /// Not finished: look again later.
    Wait,
    Write(Box<Record>),
}

pub struct Reader<'a> {
    pub store: &'a Store,
    pub settings: &'a Settings,
    pub projects: &'a Projects,
    /// Sessions of the older tables.
    sessions: HashMap<String, Option<Session>>,
    /// Sessions of the newer tables' turns: from `session_v2`, else from
    /// `session`.
    turn_sessions: HashMap<String, Option<Session>>,
    messages: HashMap<String, Option<Message>>,
    tables: Tables,
    now: i64,
}

type Found<T> = Vec<(String, Option<T>)>;
type Fetched = (Vec<Part>, Found<Message>, Found<Session>);
/// Turns, each with whether the older `message` table holds it too.
type FetchedTurns = (Vec<(Turn, bool)>, Found<Session>);

impl<'a> Reader<'a> {
    pub fn new(store: &'a Store, settings: &'a Settings, projects: &'a Projects) -> Self {
        Reader {
            store,
            settings,
            projects,
            sessions: HashMap::new(),
            turn_sessions: HashMap::new(),
            messages: HashMap::new(),
            tables: Tables::default(),
            now: 0,
        }
    }

    /// Reads what changed since `cursor` and moves it. Returns true when it
    /// stopped before the end (the limit, or asked to stop).
    pub fn pass(&mut self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        self.sessions.clear();
        self.turn_sessions.clear();
        self.messages.clear();
        self.now = time::now_ms();
        self.tables = self.store.read(rows::tables)?;
        if !self.tables.old {
            cursor.pending.clear();
        }
        if !self.tables.new {
            cursor.waiting.clear();
        }
        if self.tables.old && (self.revisit(cursor, call)? || self.parts(cursor, call)?) {
            return Ok(true);
        }
        if self.tables.new && (self.revisit_turns(cursor, call)? || self.turns(cursor, call)?) {
            return Ok(true);
        }
        if self.tables.old {
            self.threads(OLD_SESSIONS, &mut cursor.sessions, call)?;
        }
        if self.tables.new {
            self.threads(NEW_SESSIONS, &mut cursor.new_sessions, call)?;
        }
        Ok(false)
    }

    /// The parts with these ids, with their turns and sessions not read yet
    /// in this pass, in one read.
    fn fetch(&self, ids: &[String]) -> Result<Fetched, Error> {
        Ok(self.store.read(|c| {
            let parts = rows::parts(c, ids)?;
            let mut messages: Found<Message> = Vec::new();
            let mut sessions: Found<Session> = Vec::new();
            for p in &parts {
                if !self.messages.contains_key(&p.message)
                    && !messages.iter().any(|(id, _)| *id == p.message)
                {
                    messages.push((p.message.clone(), rows::message(c, &p.message)?));
                }
                if !self.sessions.contains_key(&p.session)
                    && !sessions.iter().any(|(id, _)| *id == p.session)
                {
                    let s = rows::session(c, OLD_SESSIONS, &p.session)?;
                    sessions.push((p.session.clone(), s));
                }
            }
            Ok((parts, messages, sessions))
        })?)
    }

    fn remember(&mut self, messages: Found<Message>, sessions: Found<Session>) {
        self.messages.extend(messages);
        self.sessions.extend(sessions);
    }

    /// The parts read before they were finished.
    fn revisit(&mut self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        if cursor.pending.is_empty() {
            return Ok(false);
        }
        let ids = cursor.pending.clone();
        let (parts, messages, sessions) = self.fetch(&ids)?;
        self.remember(messages, sessions);
        for id in ids.iter().filter(|id| !parts.iter().any(|p| p.id == **id)) {
            cursor.done(id);
        }
        for p in &parts {
            if call.stopping() || call.full() {
                return Ok(true);
            }
            match self.decide(p) {
                Decision::Wait => continue,
                Decision::Skip => {}
                Decision::Write(r) => self.write_part(p, r, call)?,
            }
            cursor.done(&p.id);
            cursor.parts.note(&p.id, p.updated);
        }
        Ok(false)
    }

    /// The parts changed since the cursor, in the order they changed.
    fn parts(&mut self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        let floor = cursor.parts.floor();
        let changed = self.store.read(|c| rows::changed(c, "part", floor))?;
        let wanted: Vec<(String, i64)> = changed
            .into_iter()
            .filter(|(id, t)| cursor.parts.wants(id, *t))
            .collect();
        let mut waiting = 0;
        for chunk in wanted.chunks(CHUNK) {
            if call.stopping() || call.full() {
                return Ok(true);
            }
            let ids: Vec<String> = chunk.iter().map(|(id, _)| id.clone()).collect();
            let (parts, messages, sessions) = self.fetch(&ids)?;
            self.remember(messages, sessions);
            let by_id: HashMap<&str, &Part> = parts.iter().map(|p| (p.id.as_str(), p)).collect();
            for (id, t) in chunk {
                // Gone, or changed since the listing: the next pass lists it
                // with its new time.
                let Some(p) = by_id.get(id.as_str()).filter(|p| p.updated == *t) else {
                    continue;
                };
                if call.stopping() || call.full() {
                    return Ok(true);
                }
                match self.decide(p) {
                    Decision::Skip => {}
                    Decision::Wait => {
                        cursor.wait(&p.id);
                        waiting += 1;
                    }
                    Decision::Write(r) => {
                        self.write_part(p, r, call)?;
                        cursor.done(&p.id);
                    }
                }
                cursor.parts.note(&p.id, p.updated);
            }
        }
        if waiting > 0 {
            log(format!(
                "{waiting} parts are not finished yet; they are read again later"
            ));
        }
        Ok(false)
    }

    /// The turns with these ids, with the sessions not read yet in this
    /// pass, in one read.
    fn fetch_turns(&self, ids: &[String]) -> Result<FetchedTurns, Error> {
        let old = self.tables.old;
        Ok(self.store.read(|c| {
            let mut found = Vec::new();
            let mut sessions: Found<Session> = Vec::new();
            for id in ids {
                let Some(t) = turns::turn(c, id)? else {
                    continue;
                };
                let also_old = old && rows::in_message(c, id)?;
                if !self.turn_sessions.contains_key(&t.session)
                    && !sessions.iter().any(|(id, _)| *id == t.session)
                {
                    let mut s = rows::session(c, NEW_SESSIONS, &t.session)?;
                    if s.is_none() && old {
                        s = rows::session(c, OLD_SESSIONS, &t.session)?;
                    }
                    sessions.push((t.session.clone(), s));
                }
                found.push((t, also_old));
            }
            Ok((found, sessions))
        })?)
    }

    /// The turns read before they were finished.
    fn revisit_turns(&mut self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        if cursor.waiting.is_empty() {
            return Ok(false);
        }
        let ids: Vec<String> = cursor.waiting.iter().map(|(id, _)| id.clone()).collect();
        let (found, sessions) = self.fetch_turns(&ids)?;
        self.turn_sessions.extend(sessions);
        for id in ids
            .iter()
            .filter(|id| !found.iter().any(|(t, _)| t.id == **id))
        {
            cursor.turn_done(id);
        }
        for (t, also_old) in &found {
            if call.stopping() || call.full() {
                return Ok(true);
            }
            let from = cursor.waiting_at(&t.id).unwrap_or(0);
            if self.turn(t, *also_old, from, cursor, call)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The turns changed since the cursor, in the order they changed.
    fn turns(&mut self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        let floor = cursor.turns.floor();
        let changed = self
            .store
            .read(|c| rows::changed(c, "session_message", floor))?;
        let wanted: Vec<(String, i64)> = changed
            .into_iter()
            .filter(|(id, t)| cursor.turns.wants(id, *t))
            .collect();
        for chunk in wanted.chunks(CHUNK) {
            if call.stopping() || call.full() {
                return Ok(true);
            }
            let ids: Vec<String> = chunk.iter().map(|(id, _)| id.clone()).collect();
            let (found, sessions) = self.fetch_turns(&ids)?;
            self.turn_sessions.extend(sessions);
            for (id, t) in chunk {
                let Some((turn, also_old)) = found
                    .iter()
                    .find(|(turn, _)| turn.id == *id && turn.updated == *t)
                else {
                    continue;
                };
                if call.stopping() || call.full() {
                    return Ok(true);
                }
                let from = cursor.waiting_at(id).unwrap_or(0);
                if self.turn(turn, *also_old, from, cursor, call)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Writes the records of turn `t` from block `from` on. Returns true
    /// when it stopped at the limit or when asked to stop.
    fn turn(
        &self,
        t: &Turn,
        also_old: bool,
        from: usize,
        cursor: &mut Cursor,
        call: &mut Collect,
    ) -> Result<bool, Error> {
        let session = self.turn_sessions.get(&t.session).and_then(Option::as_ref);
        let wait = match session.filter(|s| !also_old && self.settings.includes(s)) {
            None => None,
            Some(s) => {
                let (records, wait) = turns::records(t, s, from, self.settings.since, self.now);
                for (index, r) in records {
                    if call.stopping() || call.full() {
                        cursor.turn_wait(&t.id, index);
                        cursor.turns.note(&t.id, t.updated);
                        return Ok(true);
                    }
                    self.write(s, r, call)?;
                }
                wait
            }
        };
        match wait {
            Some(next) => cursor.turn_wait(&t.id, next),
            None => cursor.turn_done(&t.id),
        }
        cursor.turns.note(&t.id, t.updated);
        Ok(false)
    }

    /// Thread lines for the sessions of `table` changed since `wm`, so a
    /// new title arrives without a new record. A session with no turn
    /// (after `since`, when the source began with it) has no thread.
    fn threads(
        &mut self,
        table: &str,
        wm: &mut Watermark,
        call: &mut Collect,
    ) -> Result<(), Error> {
        let floor = wm.floor();
        let since = self.settings.since.map(|s| s.ms());
        let wanted: Vec<(String, i64)> = self
            .store
            .read(|c| rows::changed(c, table, floor))?
            .into_iter()
            .filter(|(id, t)| wm.wants(id, *t))
            .collect();
        for chunk in wanted.chunks(CHUNK) {
            let found = self.store.read(|c| {
                let mut out = Vec::new();
                for (id, _) in chunk {
                    if let Some(s) = rows::session(c, table, id)? {
                        let used = rows::has_turns(c, table, id, since)?;
                        out.push((s, used));
                    }
                }
                Ok(out)
            })?;
            for (s, used) in found {
                if used && self.settings.includes(&s) && !call.thread_written(&s.id) {
                    call.thread(&thread_of(&s, self.projects))?;
                }
            }
            for (id, t) in chunk {
                wm.note(id, *t);
            }
        }
        Ok(())
    }

    /// Writes a record of session `s`, after its thread line if this call
    /// has not written that.
    fn write(&self, s: &Session, r: Record, call: &mut Collect) -> Result<(), Error> {
        if !call.thread_written(&s.id) {
            call.thread(&thread_of(s, self.projects))?;
        }
        call.record(r)?;
        Ok(())
    }

    fn write_part(&self, p: &Part, r: Box<Record>, call: &mut Collect) -> Result<(), Error> {
        match self.sessions.get(&p.session).and_then(Option::as_ref) {
            Some(s) => self.write(s, *r, call),
            None => Ok(()),
        }
    }

    fn decide(&self, p: &Part) -> Decision {
        let (Some(Some(s)), Some(Some(m))) =
            (self.sessions.get(&p.session), self.messages.get(&p.message))
        else {
            return Decision::Skip;
        };
        if !self.settings.includes(s) {
            return Decision::Skip;
        }
        // The turn is over: what is not finished will not be.
        let over = m.completed.is_some() || m.failed || p.updated < self.now - COLD_MS;
        match p.kind.as_deref() {
            Some("text") => self.text(p, m, s, over),
            Some("tool") => self.tool(p, s, over),
            _ => Decision::Skip,
        }
    }

    fn skipped(&self, at: i64) -> bool {
        self.settings.since.is_some_and(|s| at < s.ms())
    }

    fn text(&self, p: &Part, m: &Message, s: &Session, over: bool) -> Decision {
        let Some(words) = p.text.as_deref().filter(|w| !w.trim().is_empty()) else {
            return Decision::Skip;
        };
        if p.synthetic {
            return Decision::Skip;
        }
        let (role, finished) = match m.role.as_deref() {
            Some("user") if s.parent.is_some() => (Role::Peer, true),
            Some("user") => (Role::Person, true),
            Some("assistant") if m.summary => (Role::System, p.end.is_some() || over),
            Some("assistant") => (Role::Agent, p.end.is_some() || over),
            _ => return Decision::Skip,
        };
        let at = p.start.or(m.created).unwrap_or(p.created);
        if self.skipped(at) {
            return Decision::Skip;
        }
        if !finished {
            return Decision::Wait;
        }
        let sensitivity = if role == Role::System {
            Sensitivity::Sensitive
        } else {
            Sensitivity::Normal
        };
        Decision::Write(Box::new(
            Record::message(&p.id, role, words)
                .thread(&s.id)
                .seq(p.created)
                .occurred_at(time::rfc3339_ms(at))
                .sensitivity(sensitivity),
        ))
    }

    fn tool(&self, p: &Part, s: &Session, over: bool) -> Decision {
        let outcome = match p.status.as_deref() {
            Some("completed") => "ok",
            Some("error") => "error",
            _ if over => "no_result",
            _ => return Decision::Wait,
        };
        let start = p.tool_start.unwrap_or(p.created);
        if self.skipped(start) {
            return Decision::Skip;
        }
        let mut data = json!({"tool": p.tool.as_deref().unwrap_or("unknown"), "outcome": outcome});
        if let Some(end) = p.tool_end.filter(|e| *e >= start) {
            data["duration_ms"] = json!(end - start);
        }
        if let Some(code) = p.exit {
            data["exit_code"] = json!(code);
        }
        let mut r = Record::new(&p.id, Kind::Activity)
            .thread(&s.id)
            .seq(p.created)
            .data(data)
            .occurred_at(time::rfc3339_ms(start))
            .sensitivity(Sensitivity::Normal);
        if outcome != "no_result"
            && let Some(end) = p.tool_end.filter(|e| *e >= start)
        {
            r = r.ends_at(time::rfc3339_ms(end));
        }
        Decision::Write(Box::new(r))
    }
}
