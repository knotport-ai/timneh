//! Reading one transcript from a position and writing what it holds.
//!
//! Each line is one JSON object: `role` (`user`, `assistant` or `tool`),
//! `content`, `ts` (an RFC 3339 time) and `meta`, which names the
//! conversation (`conversationKey`, `sessionId`), the kind of line
//! (`sourceType`) and, for a tool's output, the tool (`toolName`,
//! `toolCallId`, `isError`). Lines carry no id of their own: a message's
//! key is its conversation, day and byte offset.

use timneh_adapter_kit::filecursor::FileState;
use timneh_adapter_kit::lines::{self as kitlines, Lines, Resume};
use timneh_adapter_kit::{
    Collect, Error, Kind, Record, Role, Sensitivity, Since, Value, json, serde_json, since, time,
};

use crate::conversations::{said, words};
use crate::discover::Transcript;

/// The span of `seq` given to one day: a line's `seq` is its day's number
/// times this, plus its byte offset, so that a conversation's days follow
/// one another.
const DAY_SPAN: i64 = 1_000_000_000_000;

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

/// Writes the conversation's thread line unless this call has; returns
/// false when the conversation is left out.
pub type EnsureThread<'t> = dyn FnMut(&mut Collect) -> Result<bool, Error> + 't;

fn s<'v>(v: &'v Value, k: &str) -> Option<&'v str> {
    v.get(k).and_then(Value::as_str)
}

pub struct FileReader<'a> {
    file: &'a Transcript,
    settings: &'a Settings,
    /// The file changed before `since`: read it for its position only.
    pub quiet: bool,
    /// The time of the last line read in this call that had one.
    last_time: Option<String>,
    pub bad_lines: u64,
}

impl<'a> FileReader<'a> {
    pub fn new(file: &'a Transcript, settings: &'a Settings) -> Self {
        FileReader {
            file,
            settings,
            quiet: false,
            last_time: None,
            bad_lines: 0,
        }
    }

    /// The record line `v` gives, if any.
    fn record(&self, v: &Value, start: u64, at: Option<String>) -> Option<Record> {
        let conv = &self.file.conversation;
        let offset_key = format!("{conv}:{}:b{start}", self.file.day);
        let seq = self.file.day_number * DAY_SPAN + start as i64;
        let mut rec = match s(v, "role")? {
            "user" if said(v) => Record::message(offset_key, Role::Person, words(v)?),
            "assistant" if said(v) => Record::message(offset_key, Role::Agent, words(v)?),
            "tool" => {
                let meta = v.get("meta")?;
                let tool = s(meta, "toolName").filter(|t| !t.is_empty())?;
                let failed = meta.get("isError").and_then(Value::as_bool) == Some(true);
                let key = match s(meta, "toolCallId").filter(|id| !id.is_empty()) {
                    Some(id) => format!("{conv}:{id}"),
                    None => offset_key,
                };
                Record::new(key, Kind::Activity)
                    .data(json!({"tool": tool, "outcome": if failed { "error" } else { "ok" }}))
            }
            _ => return None,
        };
        rec = rec.thread(conv).seq(seq).sensitivity(Sensitivity::Normal);
        rec.occurred_at = at;
        Some(rec)
    }

    fn line(
        &mut self,
        call: &mut Collect,
        v: &Value,
        start: u64,
        thread: &mut EnsureThread,
    ) -> Result<(), Error> {
        let at = s(v, "ts").and_then(time::normalize);
        if at.is_some() {
            self.last_time.clone_from(&at);
        }
        let Some(rec) = self.record(v, start, at) else {
            return Ok(());
        };
        let when = rec.occurred_at.as_deref().or(self.last_time.as_deref());
        if self.quiet || since::skips(self.settings.since, when) {
            return Ok(());
        }
        if thread(call)? {
            call.record(rec)?;
        }
        Ok(())
    }

    /// Reads from `state` to the last complete line, or until the limit or
    /// the stop signal.
    pub fn read(
        &mut self,
        call: &mut Collect,
        state: FileState,
        thread: &mut EnsureThread,
    ) -> Result<Outcome, Error> {
        let unreadable = || Error::source("a transcript cannot be read");
        let mut reader = match kitlines::open_at(&self.file.path, state.offset, &state.tail)
            .map_err(|_| unreadable())?
        {
            Resume::Continue(r) => r,
            // Shorter or rewritten: read it again; keys repeat, so nothing
            // is lost and the node keeps one record per key.
            Resume::Restart => {
                match kitlines::open_at(&self.file.path, 0, "").map_err(|_| unreadable())? {
                    Resume::Continue(r) => r,
                    Resume::Restart => return Err(unreadable()),
                }
            }
        };
        let mut buf = Vec::new();
        loop {
            if call.stopping() || call.full() {
                return Ok(Outcome::Stopped(state_of(&reader)));
            }
            let Some(start) = reader.next_line(&mut buf).map_err(|_| unreadable())? else {
                break;
            };
            match serde_json::from_slice::<Value>(&buf) {
                Ok(v) => self.line(call, &v, start, thread)?,
                Err(_) => self.bad_lines += 1,
            }
        }
        Ok(Outcome::End(state_of(&reader)))
    }
}

fn state_of<R: std::io::Read>(reader: &Lines<R>) -> FileState {
    FileState {
        offset: reader.pos(),
        tail: reader.tail(),
        complete: false,
        extra: Value::Null,
    }
}
