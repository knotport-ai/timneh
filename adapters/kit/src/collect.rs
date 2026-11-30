//! The `collect` call as an adapter sees it: its input, and the methods that
//! write thread, record and cursor lines.

use std::collections::HashSet;
use std::fmt;
use std::io::{BufWriter, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::since::Since;
use crate::types::{Record, Thread};
use crate::validate::{self, DeclaredKinds, MAX_CURSOR_CHARS, MAX_DATA_CHARS, MAX_TEXT_CHARS};

/// Why a line was not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmitError {
    /// The reader of standard output is gone. Stop.
    Closed,
    /// `limit` records were written already. Write a cursor and stop.
    LimitReached,
    /// `data` is longer than 16,000 characters as JSON. Make it smaller.
    DataTooLarge(usize),
    /// The cursor is longer than 256,000 characters.
    CursorTooLarge(usize),
    /// The line breaks the contract; the text says how (it quotes no content).
    Invalid(String),
}

impl fmt::Display for EmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EmitError::Closed => write!(f, "standard output was closed"),
            EmitError::LimitReached => write!(f, "the record limit was reached"),
            EmitError::DataTooLarge(n) => {
                write!(f, "data has {n} characters, more than {MAX_DATA_CHARS}")
            }
            EmitError::CursorTooLarge(n) => {
                write!(f, "cursor has {n} characters, more than {MAX_CURSOR_CHARS}")
            }
            EmitError::Invalid(why) => write!(f, "invalid line: {why}"),
        }
    }
}

impl std::error::Error for EmitError {}

pub(crate) struct OutState {
    w: BufWriter<Stdout>,
    pub(crate) broken: bool,
    pub(crate) last_was_cursor: bool,
    pub(crate) cursors: u64,
}

/// Standard output, shared with the stop watchdog.
pub(crate) struct Output(pub(crate) Mutex<OutState>);

impl Output {
    pub(crate) fn new() -> Self {
        Output(Mutex::new(OutState {
            w: BufWriter::with_capacity(1 << 16, std::io::stdout()),
            broken: false,
            last_was_cursor: false,
            cursors: 0,
        }))
    }

    /// Writes one JSON line. Flushes when `flush` is set.
    pub(crate) fn line<T: Serialize>(&self, v: &T, flush: bool) -> Result<(), EmitError> {
        let mut text =
            serde_json::to_string(v).map_err(|_| EmitError::Invalid("not JSON".into()))?;
        text.push('\n');
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.broken {
            return Err(EmitError::Closed);
        }
        let ok = s.w.write_all(text.as_bytes()).is_ok() && (!flush || s.w.flush().is_ok());
        if !ok {
            s.broken = true;
            return Err(EmitError::Closed);
        }
        Ok(())
    }

    pub(crate) fn flush(&self) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.w.flush().is_err() {
            s.broken = true;
        }
    }

    pub(crate) fn mark(&self, cursor: bool) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.last_was_cursor = cursor;
        if cursor {
            s.cursors += 1;
        }
    }
}

/// One `collect` call. The adapter reads its input from the public fields
/// and writes lines through the methods.
pub struct Collect {
    /// The adapter's settings, `{}` when none were given.
    pub config: Value,
    /// The cursor from the last run, `None` the first time.
    pub cursor: Option<String>,
    /// The most records to write. `None` means no limit. When `follow` is
    /// set the limit counts per batch, from one cursor line to the next.
    pub limit: Option<u64>,
    /// Keep running and write as things happen, until standard input closes.
    pub follow: bool,
    /// Where a fresh source starts: set only when the cursor is null and
    /// the input gave `since`. See [`crate::since`].
    pub since: Option<Since>,
    out: Arc<Output>,
    stop: Arc<AtomicBool>,
    kinds: DeclaredKinds,
    in_batch: u64,
    total: u64,
    /// Threads given a full thread line (one with `started_by`) in this call.
    threads: HashSet<String>,
}

impl Collect {
    pub(crate) fn new(
        input: CollectInput,
        out: Arc<Output>,
        stop: Arc<AtomicBool>,
        kinds: DeclaredKinds,
    ) -> Self {
        Collect {
            config: input.config,
            cursor: input.cursor,
            limit: input.limit,
            follow: input.follow,
            since: input.since,
            out,
            stop,
            kinds,
            in_batch: 0,
            total: 0,
            threads: HashSet::new(),
        }
    }

    /// True once the collector closed standard input. Finish the line being
    /// read, write a cursor and return.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// True when no more records may be written before the next cursor.
    pub fn full(&self) -> bool {
        self.remaining() == 0
    }

    /// How many more records may be written before the next cursor.
    pub fn remaining(&self) -> u64 {
        match self.limit {
            None => u64::MAX,
            Some(l) => l.saturating_sub(self.in_batch),
        }
    }

    /// Records written in this call so far.
    pub fn written(&self) -> u64 {
        self.total
    }

    /// Sleeps for up to `d`. Returns false, early, when the call is stopping.
    pub fn wait(&self, d: Duration) -> bool {
        let end = Instant::now() + d;
        while Instant::now() < end {
            if self.stopping() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50).min(end - Instant::now()));
        }
        !self.stopping()
    }

    /// Writes a thread line.
    ///
    /// A node refuses a record of a thread it does not hold, and the node
    /// a call uploads to may never have seen a thread an earlier call
    /// wrote (a device's collector can move to another node). So write a
    /// thread line, with `started_by`, once in every call for each thread
    /// the call writes records of, before the first of them;
    /// [`Collect::thread_written`] says whether this call did.
    pub fn thread(&mut self, thread: &Thread) -> Result<(), EmitError> {
        let v = serde_json::to_value(thread).map_err(|_| EmitError::Invalid("not JSON".into()))?;
        let problems = validate::thread(&v);
        if !problems.is_empty() {
            return Err(EmitError::Invalid(problems.join("; ")));
        }
        self.out.line(&serde_json::json!({ "thread": v }), false)?;
        self.out.mark(false);
        if thread.started_by.is_some() && !self.threads.contains(&thread.key) {
            self.threads.insert(thread.key.clone());
        }
        Ok(())
    }

    /// True when this call wrote a thread line with `started_by` for `key`.
    pub fn thread_written(&self, key: &str) -> bool {
        self.threads.contains(key)
    }

    /// Writes a record line. Text over 100,000 characters is cut and
    /// `truncated` is set; data over 16,000 characters is refused.
    pub fn record(&mut self, mut record: Record) -> Result<(), EmitError> {
        if self.full() {
            return Err(EmitError::LimitReached);
        }
        if let Some(text) = &mut record.text
            && text.len() > MAX_TEXT_CHARS
            && let Some((cut, _)) = text.char_indices().nth(MAX_TEXT_CHARS)
        {
            text.truncate(cut);
            record.truncated = Some(true);
        }
        if let Some(data) = &record.data {
            let n = validate::json_chars(data);
            if n > MAX_DATA_CHARS {
                return Err(EmitError::DataTooLarge(n));
            }
        }
        let v = serde_json::to_value(&record).map_err(|_| EmitError::Invalid("not JSON".into()))?;
        let problems = validate::record(&v, &self.kinds);
        if !problems.is_empty() {
            return Err(EmitError::Invalid(problems.join("; ")));
        }
        self.out.line(&serde_json::json!({ "record": v }), false)?;
        self.out.mark(false);
        self.in_batch += 1;
        self.total += 1;
        Ok(())
    }

    /// Writes a cursor line and flushes. Everything written before it is
    /// covered by `cursor`; `more` says whether the source has more now.
    pub fn cursor(&mut self, cursor: &str, more: bool) -> Result<(), EmitError> {
        let n = validate::chars(cursor);
        if n > MAX_CURSOR_CHARS {
            return Err(EmitError::CursorTooLarge(n));
        }
        self.out
            .line(&serde_json::json!({ "cursor": cursor, "more": more }), true)?;
        self.out.mark(true);
        if self.follow {
            self.in_batch = 0;
        }
        Ok(())
    }
}

/// The parsed input of `collect`.
pub(crate) struct CollectInput {
    pub config: Value,
    pub cursor: Option<String>,
    pub limit: Option<u64>,
    pub follow: bool,
    pub since: Option<Since>,
}

impl CollectInput {
    pub(crate) fn parse(v: &Value) -> Result<Self, String> {
        let config = match v.get("config") {
            None | Some(Value::Null) => Value::Object(Default::default()),
            Some(c @ Value::Object(_)) => c.clone(),
            Some(_) => return Err("`config` must be an object".into()),
        };
        let cursor = match v.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err("`cursor` must be a string or null".into()),
        };
        let limit = match v.get("limit") {
            None | Some(Value::Null) => None,
            Some(l) => Some(l.as_u64().ok_or("`limit` must be a whole number")?),
        };
        let follow = match v.get("follow") {
            None | Some(Value::Null) => false,
            Some(f) => f.as_bool().ok_or("`follow` must be true or false")?,
        };
        let since = match v.get("since") {
            None | Some(Value::Null) => None,
            Some(Value::String(t)) => {
                Some(Since::parse(t).ok_or("`since` is not an RFC 3339 time")?)
            }
            Some(_) => return Err("`since` must be an RFC 3339 time or null".into()),
        };
        Ok(CollectInput {
            config,
            // `since` applies only to a fresh start.
            since: since.filter(|_| cursor.is_none()),
            cursor,
            limit,
            follow,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn since_applies_to_a_fresh_start_only() {
        let fresh =
            CollectInput::parse(&json!({"cursor": null, "since": "2026-01-02T10:00:00Z"})).unwrap();
        assert_eq!(fresh.since, Since::parse("2026-01-02T10:00:00.000Z"));
        let later =
            CollectInput::parse(&json!({"cursor": "c", "since": "2026-01-02T10:00:00Z"})).unwrap();
        assert_eq!(later.since, None);
        assert!(CollectInput::parse(&json!({"since": "today"})).is_err());
        assert!(CollectInput::parse(&json!({"since": 5})).is_err());
        assert!(CollectInput::parse(&json!({})).unwrap().since.is_none());
    }
}
