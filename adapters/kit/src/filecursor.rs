//! A cursor for adapters that read a folder of append-only files.
//!
//! Files are visited in a fixed order: by the time they were created, then
//! by identity. Files that may still grow keep a position: the byte offset
//! after the last complete line read, a hash of the bytes before it, and
//! whatever the adapter needs to continue (`extra`). Files that were read to
//! the end and have not changed for a while (cold) keep no position.
//! Instead the cursor keeps a few segments of the visiting order, each with
//! a watermark time: every file in a segment that has not changed since its
//! watermark was read to the end, or keeps a position.
//!
//! A file counts as read only when it was read: a pass that stops part way
//! (at the limit, or when asked to stop) ends its segment just before the
//! first file it did not finish, so a file not yet reached is never inside
//! one. A file created later, or changed after its segment's watermark, is
//! read; a summarised file that changes is read again from the start.
//! Reading an item twice gives the same key, so that costs a repeat, never a
//! loss. The cursor needs a few dozen characters besides the positions,
//! however many files there are.
//!
//! Per pass:
//!
//! 1. [`FileCursor::decode`] the input cursor.
//! 2. List every file as a [`FileKey`], sort them with [`FileCursor::sort`]
//!    and call [`FileCursor::begin_run`].
//! 3. For each file in that order, ask [`FileCursor::plan`], read, and record
//!    the result with [`FileCursor::keep`] (stopped part way) or
//!    [`FileCursor::settle`] (read to the end).
//! 4. If the pass stops before a file, call [`FileCursor::stop_before`] with
//!    it; if it visited every file, call [`FileCursor::complete`].
//! 5. Write [`FileCursor::encode`] as the cursor.
//!
//! When following, a file that a change notification names can be read
//! between passes: call [`FileCursor::touch`] for it, then plan and read it
//! as above, without steps 2 and 4.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use crate::hash;

/// A file unchanged for this long, and read to the end, is summarised.
pub const COLD_MS: i64 = 2 * 3600 * 1000;

/// Margin for clocks and coarse modification times.
const MARGIN_MS: i64 = 2000;

/// The most segments kept. Files beyond the last one are read again.
const MAX_SEGMENTS: usize = 32;

/// The cursor format. Older cursors keep their positions, and every other
/// file is read again.
const VERSION: u64 = 3;

/// One file as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKey {
    /// [`FileCursor::id`] of the file's identity.
    pub id: String,
    /// When the file was created, in milliseconds since the epoch; its
    /// modification time where the system does not say.
    pub born_ms: i64,
    /// When the file last changed, in milliseconds since the epoch.
    pub mtime_ms: i64,
}

impl FileKey {
    pub fn new(identity: &str, born_ms: i64, mtime_ms: i64) -> Self {
        FileKey {
            id: FileCursor::id(identity),
            born_ms,
            mtime_ms,
        }
    }

    fn order(&self) -> (i64, &str) {
        (self.born_ms, self.id.as_str())
    }
}

/// The position in one file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileState {
    pub offset: u64,
    pub tail: String,
    /// True when the file was read to its end.
    pub complete: bool,
    /// The adapter's own state for this file, `Value::Null` when none.
    pub extra: Value,
}

impl FileState {
    pub fn start() -> Self {
        FileState {
            offset: 0,
            tail: String::new(),
            complete: false,
            extra: Value::Null,
        }
    }
}

/// What to do with one file.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Read to the end before and unchanged since.
    Skip,
    /// Continue from a stored position.
    Continue(FileState),
    /// Not read yet, or changed after it was summarised: read from the start.
    Start,
}

/// Files with an order before `end` (and after the previous segment's end)
/// that did not change since `watermark` were read.
#[derive(Debug, Clone, PartialEq)]
struct Segment {
    end_born: i64,
    end_id: String,
    watermark: i64,
}

impl Segment {
    fn cmp_key(&self, born: i64, id: &str) -> Ordering {
        (born, id).cmp(&(self.end_born, self.end_id.as_str()))
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileCursor {
    segments: Vec<Segment>,
    active: BTreeMap<String, FileState>,
    /// Files read and unchanged, found by the last listing or settled since.
    done: HashSet<String>,
    run_start: i64,
    /// The adapter's own state for the whole source.
    pub extra: Value,
}

impl FileCursor {
    /// The identity hash stored for `identity` (a path or a file name).
    pub fn id(identity: &str) -> String {
        hash::short(identity.as_bytes())
    }

    /// True when a file with this modification time counts as cold.
    pub fn is_cold(mtime_ms: i64, now_ms: i64) -> bool {
        mtime_ms < now_ms - COLD_MS
    }

    /// Sorts files into the order passes visit them.
    pub fn sort<T>(files: &mut [T], key: impl Fn(&T) -> &FileKey) {
        files.sort_by(|a, b| key(a).order().cmp(&key(b).order()));
    }

    /// Reads a cursor written by [`FileCursor::encode`], or an empty one.
    /// A cursor of an older format keeps its positions; every other file
    /// is read again.
    pub fn decode(cursor: Option<&str>) -> Result<Self, String> {
        let mut c = FileCursor::default();
        let Some(text) = cursor.filter(|t| !t.is_empty()) else {
            return Ok(c);
        };
        let v: Value =
            serde_json::from_str(text).map_err(|_| "the cursor is not JSON".to_string())?;
        let version = v.get("v").and_then(Value::as_u64).unwrap_or(0);
        if !(1..=VERSION).contains(&version) {
            return Err("the cursor has an unknown version".into());
        }
        if let Some(a) = v.get("a").and_then(Value::as_object) {
            for (id, s) in a {
                let s = s.as_array().ok_or("a file position is not a list")?;
                let offset = s
                    .first()
                    .and_then(Value::as_u64)
                    .ok_or("a file offset is missing")?;
                let tail = s.get(1).and_then(Value::as_str).unwrap_or("").to_string();
                let complete = s.get(2).and_then(Value::as_u64) == Some(1);
                let extra = s.get(3).cloned().unwrap_or(Value::Null);
                c.active.insert(
                    id.clone(),
                    FileState {
                        offset,
                        tail,
                        complete,
                        extra,
                    },
                );
            }
        }
        if version == VERSION {
            for s in v.get("s").and_then(Value::as_array).into_iter().flatten() {
                let seg = (|| {
                    Some(Segment {
                        end_born: s.get(0)?.as_i64()?,
                        end_id: s.get(1)?.as_str()?.to_string(),
                        watermark: s.get(2)?.as_i64()?,
                    })
                })()
                .ok_or("a cursor segment is damaged")?;
                c.segments.push(seg);
            }
            c.extra = v.get("x").cloned().unwrap_or(Value::Null);
        }
        Ok(c)
    }

    /// True when the segments say this file was read.
    fn read_before(&self, f: &FileKey) -> bool {
        self.segments
            .iter()
            .find(|s| s.cmp_key(f.born_ms, &f.id) == Ordering::Less)
            .is_some_and(|s| f.mtime_ms < s.watermark)
    }

    /// Starts a pass over all the files listed now.
    pub fn begin_run(&mut self, listing: &[FileKey], run_start_ms: i64) {
        let present: HashSet<&str> = listing.iter().map(|f| f.id.as_str()).collect();
        self.active.retain(|id, _| present.contains(id.as_str()));
        self.done = listing
            .iter()
            .filter(|f| !self.active.contains_key(&f.id) && self.read_before(f))
            .map(|f| f.id.clone())
            .collect();
        self.run_start = run_start_ms;
    }

    fn watermark(&self) -> i64 {
        self.run_start - MARGIN_MS
    }

    /// The pass stopped before reaching `f`, which it did not finish: the
    /// files before it in the order were read; those after keep what the
    /// cursor said of them before.
    pub fn stop_before(&mut self, f: &FileKey) {
        let mut segments = vec![Segment {
            end_born: f.born_ms,
            end_id: f.id.clone(),
            watermark: self.watermark(),
        }];
        segments.extend(
            self.segments
                .iter()
                .filter(|s| s.cmp_key(f.born_ms, &f.id) == Ordering::Less)
                .cloned(),
        );
        segments.truncate(MAX_SEGMENTS);
        self.segments = segments;
    }

    /// The pass visited every file listed.
    pub fn complete(&mut self) {
        self.segments = vec![Segment {
            end_born: self.watermark(),
            end_id: String::new(),
            watermark: self.watermark(),
        }];
    }

    /// For a file named by a change notification, between passes: it is
    /// read again if it changed since the last listing.
    pub fn touch(&mut self, f: &FileKey) {
        if f.mtime_ms >= self.watermark() {
            self.done.remove(&f.id);
        }
    }

    pub fn plan(&self, id: &str) -> Plan {
        if let Some(s) = self.active.get(id) {
            Plan::Continue(s.clone())
        } else if self.done.contains(id) {
            Plan::Skip
        } else {
            Plan::Start
        }
    }

    /// Identities of the files that keep a position.
    pub fn active_ids(&self) -> Vec<String> {
        self.active.keys().cloned().collect()
    }

    /// Stores a position in a file that may still grow.
    pub fn keep(&mut self, id: &str, state: FileState) {
        self.done.remove(id);
        self.active.insert(id.to_string(), state);
    }

    /// Records a file read to its end: summarised when it has not changed
    /// for `cold_ms` (and lies where the segments will cover it), kept with
    /// its position otherwise. A summarised file loses `extra`, so finish
    /// whatever it holds before settling it.
    pub fn settle(&mut self, f: &FileKey, mut state: FileState, now_ms: i64, cold_ms: i64) {
        state.complete = true;
        let covered =
            f.mtime_ms < self.watermark() && (f.born_ms, f.id.as_str()) < (self.watermark(), "");
        if f.mtime_ms < now_ms - cold_ms && covered {
            self.active.remove(&f.id);
            self.done.insert(f.id.clone());
        } else {
            self.keep(&f.id, state);
        }
    }

    /// Number of files with a position, and of summarised files.
    pub fn counts(&self) -> (usize, usize) {
        (self.active.len(), self.done.len())
    }

    /// The cursor string. When it would be longer than `max_chars`, files
    /// read to the end lose their positions (they are read again from the
    /// start if they change).
    pub fn encode(&mut self, max_chars: usize) -> Result<String, String> {
        let mut text = self.render();
        if text.len() > max_chars {
            self.active.retain(|_, s| !s.complete);
            text = self.render();
        }
        if text.len() > max_chars {
            return Err(format!("the cursor needs {} characters", text.len()));
        }
        Ok(text)
    }

    fn render(&self) -> String {
        let mut a = serde_json::Map::new();
        for (id, s) in &self.active {
            let mut entry = vec![json!(s.offset), json!(s.tail), json!(u8::from(s.complete))];
            if !s.extra.is_null() {
                entry.push(s.extra.clone());
            }
            a.insert(id.clone(), Value::Array(entry));
        }
        let s: Vec<Value> = self
            .segments
            .iter()
            .map(|s| json!([s.end_born, s.end_id, s.watermark]))
            .collect();
        let mut v = json!({"v": VERSION, "s": s, "a": a});
        if !self.extra.is_null() {
            v["x"] = self.extra.clone();
        }
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, born: i64, mtime: i64) -> FileKey {
        FileKey::new(name, born, mtime)
    }

    fn st(offset: u64) -> FileState {
        FileState {
            offset,
            tail: "t".into(),
            complete: false,
            extra: Value::Null,
        }
    }

    #[test]
    fn lifecycle() {
        let now = 100 * COLD_MS;
        let a = key("a", 1, 1);
        let b = key("b", 2, now - 10);
        let mut c = FileCursor::decode(None).unwrap();
        c.begin_run(&[a.clone(), b.clone()], now);
        assert_eq!(c.plan(&a.id), Plan::Start);
        c.settle(&a, st(10), now, COLD_MS);
        c.settle(&b, st(10), now, COLD_MS);
        c.complete();
        let text = c.encode(10_000).unwrap();
        let mut c2 = FileCursor::decode(Some(&text)).unwrap();
        // Unchanged: a stays summarised, b keeps its position.
        c2.begin_run(&[a.clone(), b.clone()], now + 1000);
        assert_eq!(c2.plan(&a.id), Plan::Skip);
        assert!(matches!(c2.plan(&b.id), Plan::Continue(s) if s.offset == 10));
        // A file created after the pass is not read yet, whatever its time.
        let late = key("late", now, 1);
        c2.begin_run(&[a.clone(), late.clone()], now + 2000);
        assert_eq!(c2.plan(&late.id), Plan::Start);
        // a changed after the watermark: read again.
        let a2 = key("a", 1, now + 5000);
        c2.touch(&a2);
        assert_eq!(c2.plan(&a.id), Plan::Start);
    }

    #[test]
    fn a_file_not_reached_is_never_read() {
        let now = 100 * COLD_MS;
        // Many old files, a pass that stops after the first ten each time.
        let files: Vec<FileKey> = (0..200).map(|i| key(&format!("f{i}"), i, 5)).collect();
        let mut text: Option<String> = None;
        let mut read = HashSet::new();
        for call in 0..40 {
            let mut c = FileCursor::decode(text.as_deref()).unwrap();
            let t = now + call * 10_000;
            c.begin_run(&files, t);
            let mut n = 0;
            let mut stopped = false;
            for f in &files {
                match c.plan(&f.id) {
                    Plan::Skip => continue,
                    _ if n == 10 => {
                        c.stop_before(f);
                        stopped = true;
                        break;
                    }
                    _ => {
                        n += 1;
                        read.insert(f.id.clone());
                        c.settle(f, st(1), t, COLD_MS);
                    }
                }
            }
            if !stopped {
                c.complete();
            }
            // Every file the cursor would skip next time was read.
            text = Some(c.encode(256_000).unwrap());
            let mut next = FileCursor::decode(text.as_deref()).unwrap();
            next.begin_run(&files, t + 5000);
            for f in &files {
                if next.plan(&f.id) == Plan::Skip {
                    assert!(read.contains(&f.id), "a file was skipped unread");
                }
            }
        }
        assert_eq!(read.len(), 200);
        assert!(text.unwrap().len() < 200);
    }

    #[test]
    fn a_stop_keeps_what_lies_after_it() {
        let now = 100 * COLD_MS;
        let files: Vec<FileKey> = (0..5).map(|i| key(&format!("f{i}"), i, 5)).collect();
        let mut c = FileCursor::decode(None).unwrap();
        c.begin_run(&files, now);
        for f in &files {
            c.settle(f, st(1), now, COLD_MS);
        }
        c.complete();
        // f1 changes; the next pass stops before it.
        let mut changed = files.clone();
        changed[1].mtime_ms = now + 100;
        let mut c2 = FileCursor::decode(Some(&c.encode(10_000).unwrap())).unwrap();
        c2.begin_run(&changed, now + 1000);
        assert_eq!(c2.plan(&files[1].id), Plan::Start);
        c2.stop_before(&changed[1]);
        let mut c3 = FileCursor::decode(Some(&c2.encode(10_000).unwrap())).unwrap();
        c3.begin_run(&changed, now + 2000);
        assert_eq!(c3.plan(&files[0].id), Plan::Skip);
        assert_eq!(c3.plan(&files[1].id), Plan::Start);
        assert_eq!(
            c3.plan(&files[3].id),
            Plan::Skip,
            "files after the stop are still read"
        );
    }

    #[test]
    fn old_cursors_keep_positions_and_read_the_rest() {
        let old = r#"{"v":2,"w":99999999999,"a":{"AAAAAAAA":[5,"t",0]},"b":"____"}"#;
        let mut c = FileCursor::decode(Some(old)).unwrap();
        let other = key("other", 1, 1);
        c.begin_run(
            &[
                FileKey {
                    id: "AAAAAAAA".into(),
                    born_ms: 1,
                    mtime_ms: 1,
                },
                other.clone(),
            ],
            10_000,
        );
        assert!(matches!(c.plan("AAAAAAAA"), Plan::Continue(s) if s.offset == 5));
        assert_eq!(c.plan(&other.id), Plan::Start);
    }

    #[test]
    fn rejects_damage() {
        assert!(FileCursor::decode(Some("nope")).is_err());
        assert!(FileCursor::decode(Some(r#"{"v":9}"#)).is_err());
        assert!(FileCursor::decode(Some(r#"{"v":3,"s":[["x"]]}"#)).is_err());
    }
}
