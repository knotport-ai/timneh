//! Reading a SQLite database that another program owns and may be writing
//! while it is read. Needs the `sqlite` feature.
//!
//! [`Store::read`] opens a read-only connection, runs a closure in one read
//! transaction and closes the connection again: the closure sees one
//! consistent state, and nothing is held open between reads. A read never
//! writes to the database and never checkpoints it. How it opens depends on
//! the journal mode the database file's header names:
//!
//! - Rollback journal: read-only, with the usual shared lock.
//! - Write-ahead log, with its `-wal` and `-shm` files present (a program
//!   has the database open, or left them behind): read-only, and the
//!   `-shm` index is opened read-only too, so the read neither rebuilds the
//!   index nor records its place in it. When SQLite cannot read that way (a
//!   writer is active and no reader slot fits), the read is made again as
//!   an ordinary read-only reader, which records its place in the `-shm`
//!   file as every reader does.
//! - Write-ahead log, without those files: no program has the database
//!   open, so all of it is in the main file. SQLite would create both files
//!   to read it; instead it is read as immutable, without locks or side
//!   files, and the read counts only if the main file has the same size and
//!   modification time after it as before.
//!
//! Between looking for the side files and opening there are microseconds;
//! a program that closes the database in exactly that moment can be left
//! with an empty `-wal` file, which SQLite ignores and removes on the next
//! close.
//!
//! A busy or locked database is tried again for about two seconds; then the
//! read fails with [`Problem::Busy`]. The closure may run more than once, so
//! it should only read and return what it read; write records after
//! [`Store::read`] returns.
//!
//! [`Watermark`] is a cursor for rows that carry the time they last
//! changed.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub use rusqlite;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde_json::{Value, json};

use crate::hash;
use crate::run::Error;

/// Why a read failed. A message never quotes the database's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is no file at the path.
    Missing,
    /// The database stayed busy or locked.
    Busy,
    /// The file is not a database this reader can read, or a query failed.
    Unreadable(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Missing => write!(f, "the database cannot be found"),
            Problem::Busy => write!(f, "the database stayed busy; a later run reads it"),
            Problem::Unreadable(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Problem {}

impl From<Problem> for Error {
    fn from(p: Problem) -> Error {
        let code = match p {
            Problem::Missing => "source_unavailable",
            Problem::Busy => "source_busy",
            Problem::Unreadable(_) => "source_unreadable",
        };
        Error::new(code, p.to_string())
    }
}

/// Pauses before the attempts after the first, adding up to 1.95 seconds.
const BACKOFF_MS: [u64; 7] = [50, 100, 200, 400, 400, 400, 400];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Plain,
    ShmReadOnly,
    Immutable,
}

/// A file's size and modification time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn file_stamp(p: &Path) -> Option<FileStamp> {
    let md = fs::metadata(p).ok()?;
    Some(FileStamp {
        len: md.len(),
        modified: md.modified().ok(),
    })
}

/// What changes when a program commits to the database: the size and
/// modification time of the database file and of its `-wal` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    db: Option<FileStamp>,
    wal: Option<FileStamp>,
}

/// A database read by path.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

enum Retry {
    /// Busy, locked or changed while read: try again after a pause.
    Again,
    /// The read-only index cannot be used: read as an ordinary reader.
    Plain,
    Fail(Problem),
}

impl Store {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Store { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn side(&self, suffix: &str) -> PathBuf {
        let mut s = self.path.clone().into_os_string();
        s.push(suffix);
        PathBuf::from(s)
    }

    /// True when a file is at the path.
    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    /// The current [`Stamp`]: compare two to learn whether anything may
    /// have been committed between them, without opening the database.
    pub fn stamp(&self) -> Stamp {
        Stamp {
            db: file_stamp(&self.path),
            wal: file_stamp(&self.side("-wal")),
        }
    }

    /// True when the header says the database uses a write-ahead log.
    fn wal_mode(&self) -> Result<bool, Problem> {
        let mut f = match fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Problem::Missing),
            Err(_) => {
                return Err(Problem::Unreadable(
                    "the database file cannot be opened".into(),
                ));
            }
        };
        let mut header = [0u8; 100];
        let mut n = 0;
        while n < header.len() {
            match f.read(&mut header[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(_) => {
                    return Err(Problem::Unreadable(
                        "the database file cannot be read".into(),
                    ));
                }
            }
        }
        if n == 0 {
            // An empty file is an empty database.
            return Ok(false);
        }
        if n < header.len() || &header[..16] != b"SQLite format 3\0" {
            return Err(Problem::Unreadable(
                "the file is not a SQLite database".into(),
            ));
        }
        Ok(header[18] == 2 || header[19] == 2)
    }

    fn mode(&self) -> Result<Mode, Problem> {
        if !self.wal_mode()? {
            return Ok(Mode::Plain);
        }
        if self.side("-wal").is_file() && self.side("-shm").is_file() {
            Ok(Mode::ShmReadOnly)
        } else {
            Ok(Mode::Immutable)
        }
    }

    fn connect(&self, mode: Mode) -> rusqlite::Result<Connection> {
        let params = match mode {
            Mode::Plain => "mode=ro",
            Mode::ShmReadOnly => "mode=ro&readonly_shm=1",
            Mode::Immutable => "mode=ro&immutable=1",
        };
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(uri(&self.path, params), flags)?;
        // Retry at the transaction boundary. SQLite's own busy handler
        // counts requested sleeps and can wait much longer on a coarse timer.
        conn.busy_timeout(Duration::ZERO)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        conn.pragma_update(None, "query_only", true)?;
        conn.pragma_update(None, "temp_store", "memory")?;
        Ok(conn)
    }

    /// Runs `f` in one read transaction and returns what it returned.
    /// Tries again while the database is busy or locked, for about two
    /// seconds, so `f` may run more than once.
    pub fn read<T>(&self, f: impl FnMut(&Connection) -> rusqlite::Result<T>) -> Result<T, Problem> {
        self.read_with_backoff(f, std::thread::sleep)
    }

    fn read_with_backoff<T>(
        &self,
        mut f: impl FnMut(&Connection) -> rusqlite::Result<T>,
        mut pause: impl FnMut(Duration),
    ) -> Result<T, Problem> {
        let mut plain = false;
        let mut pauses = BACKOFF_MS.iter();
        loop {
            match self.attempt(&mut f, plain) {
                Ok(v) => return Ok(v),
                Err(Retry::Fail(p)) => return Err(p),
                Err(Retry::Plain) if !plain => plain = true,
                Err(Retry::Plain | Retry::Again) => match pauses.next() {
                    Some(ms) => pause(Duration::from_millis(*ms)),
                    None => return Err(Problem::Busy),
                },
            }
        }
    }

    fn attempt<T>(
        &self,
        f: &mut impl FnMut(&Connection) -> rusqlite::Result<T>,
        plain: bool,
    ) -> Result<T, Retry> {
        let mode = if plain {
            Mode::Plain
        } else {
            self.mode().map_err(Retry::Fail)?
        };
        let before = (mode == Mode::Immutable).then(|| file_stamp(&self.path));
        let conn = self.connect(mode).map_err(|e| classify(&e, mode))?;
        let result = (|| {
            conn.execute_batch("BEGIN")?;
            let v = f(&conn)?;
            conn.execute_batch("COMMIT")?;
            Ok(v)
        })();
        drop(conn);
        let v = result.map_err(|e| classify(&e, mode))?;
        if let Some(before) = before
            && file_stamp(&self.path) != before
        {
            return Err(Retry::Again);
        }
        Ok(v)
    }
}

fn classify(e: &rusqlite::Error, mode: Mode) -> Retry {
    let Some(code) = e.sqlite_error_code() else {
        return Retry::Fail(Problem::Unreadable(
            "a value in the database has an unexpected type".into(),
        ));
    };
    match code {
        ErrorCode::DatabaseBusy
        | ErrorCode::DatabaseLocked
        | ErrorCode::FileLockingProtocolFailed => Retry::Again,
        ErrorCode::ReadOnly if mode == Mode::ShmReadOnly => Retry::Plain,
        // A rollback the owning program has to make first.
        ErrorCode::ReadOnly => Retry::Again,
        // The side files came or went between looking and opening.
        ErrorCode::CannotOpen if mode != Mode::Plain => Retry::Again,
        // A checkpoint while the main file was read without locks.
        ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase if mode == Mode::Immutable => {
            Retry::Again
        }
        ErrorCode::CannotOpen | ErrorCode::PermissionDenied => {
            Retry::Fail(Problem::Unreadable("the database cannot be opened".into()))
        }
        ErrorCode::Unknown => Retry::Fail(Problem::Unreadable(
            "the database does not have the tables or columns this adapter reads".into(),
        )),
        other => Retry::Fail(Problem::Unreadable(format!(
            "the database cannot be read ({other:?})"
        ))),
    }
}

/// A `file:` URI for `path` with query `params`.
fn uri(path: &Path, params: &str) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:");
    let drive = text.as_bytes().get(1) == Some(&b':');
    if text.starts_with('/') {
        out.push_str("//");
    } else if drive {
        out.push_str("///");
    }
    for b in text.bytes() {
        if b <= b' ' || b >= 0x7f || matches!(b, b'%' | b'?' | b'#') {
            out.push_str(&format!("%{b:02x}"));
        } else {
            out.push(b as char);
        }
    }
    out.push('?');
    out.push_str(params);
    out
}

/// The most rows a [`Watermark`] remembers.
pub const MAX_SEEN: usize = 2048;

/// A cursor for rows that carry the time they last changed (any unit, such
/// as milliseconds), read in that order.
///
/// It keeps the latest time read and the rows read within `margin` before
/// it, by a hash of their key. A row changed before the floor counts as
/// read; a row at or after it is wanted unless it was read at that same
/// time. The margin covers a row that becomes visible after rows with a
/// later time, as when a transaction commits after another that began
/// later. A row that changes again gets a later time and is wanted again.
///
/// When more than [`MAX_SEEN`] rows fall within the margin, the oldest are
/// forgotten and the floor rises past them, so a late row there would be
/// missed; a remembered row is never read twice.
#[derive(Debug, Clone, PartialEq)]
pub struct Watermark {
    margin: i64,
    at: Option<i64>,
    lo: Option<i64>,
    /// Time to the hashes of the rows read with that time.
    seen: BTreeMap<i64, Vec<String>>,
    count: usize,
}

impl Watermark {
    pub fn new(margin: i64) -> Self {
        Watermark {
            margin,
            at: None,
            lo: None,
            seen: BTreeMap::new(),
            count: 0,
        }
    }

    /// Reads what [`Watermark::encode`] wrote, or an empty one for `None`.
    pub fn decode(v: Option<&Value>, margin: i64) -> Result<Self, String> {
        let mut w = Watermark::new(margin);
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return Ok(w);
        };
        let damaged = || "a watermark in the cursor is damaged".to_string();
        let o = v.as_object().ok_or_else(damaged)?;
        let int = |k: &str| -> Result<Option<i64>, String> {
            match o.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(x) => x.as_i64().map(Some).ok_or_else(damaged),
            }
        };
        w.at = int("a")?;
        w.lo = int("l")?;
        for g in o.get("s").and_then(Value::as_array).into_iter().flatten() {
            let delta = g.get(0).and_then(Value::as_i64).ok_or_else(damaged)?;
            let hashes = g.get(1).and_then(Value::as_str).ok_or_else(damaged)?;
            let at = w.at.ok_or_else(damaged)?;
            if !hashes.is_ascii() || hashes.len() % 8 != 0 {
                return Err(damaged());
            }
            let list: Vec<String> = (0..hashes.len())
                .step_by(8)
                .map(|i| hashes[i..i + 8].to_string())
                .collect();
            w.count += list.len();
            w.seen.entry(at - delta).or_default().extend(list);
        }
        Ok(w)
    }

    /// The cursor's form, after forgetting the rows below the margin.
    pub fn encode(&mut self) -> Value {
        self.prune();
        let mut v = json!({});
        if let Some(a) = self.at {
            v["a"] = json!(a);
            let groups: Vec<Value> = self
                .seen
                .iter()
                .map(|(t, h)| json!([a - t, h.concat()]))
                .collect();
            if !groups.is_empty() {
                v["s"] = Value::Array(groups);
            }
        }
        if let Some(l) = self.lo {
            v["l"] = json!(l);
        }
        v
    }

    fn prune(&mut self) {
        if let Some(a) = self.at {
            let keep = self.seen.split_off(&(a - self.margin));
            self.seen = keep;
        }
        self.count = self.seen.values().map(Vec::len).sum();
        while self.count > MAX_SEEN {
            let Some((t, list)) = self.seen.pop_first() else {
                break;
            };
            self.count -= list.len();
            self.lo = Some(self.lo.map_or(t + 1, |l| l.max(t + 1)));
        }
    }

    /// Leaves out every row changed before `t`.
    pub fn start_at(&mut self, t: i64) {
        self.lo = Some(self.lo.map_or(t, |l| l.max(t)));
    }

    /// The latest time read.
    pub fn at(&self) -> Option<i64> {
        self.at
    }

    /// Rows changed before this time count as read; `None` while every row
    /// is wanted. Query the rows changed at or after it.
    pub fn floor(&self) -> Option<i64> {
        let below = self.at.map(|a| a.saturating_sub(self.margin));
        match (below, self.lo) {
            (Some(b), Some(l)) => Some(b.max(l)),
            (b, l) => b.or(l),
        }
    }

    fn seen_at(&self, key: &str, t: i64) -> bool {
        let h = hash::short(key.as_bytes());
        self.seen.get(&t).is_some_and(|list| list.contains(&h))
    }

    /// True when the row `key`, changed at `t`, has not been read.
    pub fn wants(&self, key: &str, t: i64) -> bool {
        self.floor().is_none_or(|f| t >= f) && !self.seen_at(key, t)
    }

    /// Records that the row `key`, changed at `t`, was read.
    pub fn note(&mut self, key: &str, t: i64) {
        if self.seen_at(key, t) {
            return;
        }
        self.at = Some(self.at.map_or(t, |a| a.max(t)));
        self.seen
            .entry(t)
            .or_default()
            .push(hash::short(key.as_bytes()));
        self.count += 1;
    }
}

#[cfg(test)]
#[path = "sqlite_tests.rs"]
mod tests;
