//! Reading files of lines that are appended to while they are read.
//!
//! [`Lines`] returns complete lines only: a last line without its newline is
//! still being written and is left for the next read. It keeps the byte
//! offset after the last complete line and a short hash of the bytes before
//! it, so a later call can check that the file was not rewritten before it
//! continues from the same offset.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::hash;

/// How many bytes before an offset the tail hash covers.
pub const TAIL: usize = 64;

/// Lines longer than this are skipped, not held in memory.
pub const MAX_LINE: usize = 256 << 20;

/// A line reader over any byte stream.
pub struct Lines<R: Read> {
    r: BufReader<R>,
    pos: u64,
    window: Vec<u8>,
    /// Set once a line without its newline was met; nothing after it is read.
    pub partial: bool,
    /// Lines skipped because they were longer than [`MAX_LINE`].
    pub overlong: u64,
}

impl<R: Read> Lines<R> {
    /// A reader whose stream is at byte `pos` of the file, with `window`
    /// holding the bytes just before `pos` (at most [`TAIL`]).
    pub fn new(r: R, pos: u64, window: Vec<u8>) -> Self {
        Lines {
            r: BufReader::with_capacity(1 << 16, r),
            pos,
            window,
            partial: false,
            overlong: 0,
        }
    }

    /// The same reader over a boxed stream, so plain and compressed files
    /// can share one type. Bytes already buffered are kept.
    pub fn boxed(self) -> Lines<Box<dyn Read>>
    where
        R: 'static,
    {
        let buffered = self.r.buffer().to_vec();
        let inner = self.r.into_inner();
        Lines {
            r: BufReader::with_capacity(1 << 16, Box::new(io::Cursor::new(buffered).chain(inner))),
            pos: self.pos,
            window: self.window,
            partial: self.partial,
            overlong: self.overlong,
        }
    }

    /// Byte offset after the last complete line read.
    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// Hash of the bytes just before [`Lines::pos`]. Store it with the offset.
    pub fn tail(&self) -> String {
        hash::short(&self.window)
    }

    fn push_window(&mut self, bytes: &[u8]) {
        if bytes.len() >= TAIL {
            self.window.clear();
            self.window.extend_from_slice(&bytes[bytes.len() - TAIL..]);
        } else {
            self.window.extend_from_slice(bytes);
            let extra = self.window.len().saturating_sub(TAIL);
            self.window.drain(..extra);
        }
    }

    /// Reads the next complete line into `buf`, without its newline, and
    /// returns the offset where it starts. `None` at the end of the stream
    /// or at a line that is not complete yet.
    pub fn next_line(&mut self, buf: &mut Vec<u8>) -> io::Result<Option<u64>> {
        loop {
            if self.partial {
                return Ok(None);
            }
            buf.clear();
            let start = self.pos;
            let n = (&mut self.r)
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', buf)?;
            if n == 0 {
                return Ok(None);
            }
            if buf.last() != Some(&b'\n') {
                if n > MAX_LINE {
                    // Too long to hold: skip to the end of the line.
                    let mut skipped = n as u64;
                    let mut tail = Vec::new();
                    loop {
                        tail.clear();
                        let m = (&mut self.r).take(1 << 20).read_until(b'\n', &mut tail)?;
                        skipped += m as u64;
                        if m == 0 {
                            self.partial = true;
                            return Ok(None);
                        }
                        if tail.last() == Some(&b'\n') {
                            break;
                        }
                    }
                    self.pos += skipped;
                    self.push_window(&tail);
                    self.overlong += 1;
                    continue;
                }
                self.partial = true;
                return Ok(None);
            }
            self.pos += n as u64;
            let line = std::mem::take(buf);
            self.push_window(&line);
            *buf = line;
            buf.pop();
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return Ok(Some(start));
        }
    }

    /// Reads and drops bytes up to `target`, keeping the tail window, for
    /// streams that cannot seek (a compressed file). False if the stream
    /// ends first.
    pub fn skip_to(&mut self, target: u64) -> io::Result<bool> {
        let mut chunk = vec![0u8; 1 << 16];
        while self.pos < target {
            let want = ((target - self.pos) as usize).min(chunk.len());
            let n = self.r.read(&mut chunk[..want])?;
            if n == 0 {
                return Ok(false);
            }
            self.pos += n as u64;
            let bytes = chunk[..n].to_vec();
            self.push_window(&bytes);
        }
        Ok(true)
    }
}

/// Where a stored position leads.
pub enum Resume<R: Read> {
    /// The file is as it was: continue with this reader.
    Continue(Lines<R>),
    /// The file is shorter than the offset or its bytes before the offset
    /// changed: read it again from the start.
    Restart,
}

/// Opens a plain file at `offset` after checking `tail`, the hash
/// [`Lines::tail`] gave at that offset. With `offset` 0 it always continues.
pub fn open_at(path: &Path, offset: u64, tail: &str) -> io::Result<Resume<File>> {
    let mut f = File::open(path)?;
    if offset == 0 {
        return Ok(Resume::Continue(Lines::new(f, 0, Vec::new())));
    }
    if f.metadata()?.len() < offset {
        return Ok(Resume::Restart);
    }
    let back = offset.min(TAIL as u64);
    f.seek(SeekFrom::Start(offset - back))?;
    let mut window = vec![0u8; back as usize];
    f.read_exact(&mut window)?;
    if hash::short(&window) != tail {
        return Ok(Resume::Restart);
    }
    Ok(Resume::Continue(Lines::new(f, offset, window)))
}

/// Skips a stream that cannot seek to `offset` and checks `tail` there.
pub fn skip_at<R: Read>(r: R, offset: u64, tail: &str) -> io::Result<Resume<R>> {
    let mut lines = Lines::new(r, 0, Vec::new());
    if offset == 0 {
        return Ok(Resume::Continue(lines));
    }
    if !lines.skip_to(offset)? || lines.tail() != tail {
        return Ok(Resume::Restart);
    }
    Ok(Resume::Continue(lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(data: &[u8]) -> (Vec<String>, u64, bool) {
        let mut l = Lines::new(data, 0, Vec::new());
        let mut buf = Vec::new();
        let mut out = Vec::new();
        while l.next_line(&mut buf).unwrap().is_some() {
            out.push(String::from_utf8(buf.clone()).unwrap());
        }
        (out, l.pos(), l.partial)
    }

    #[test]
    fn complete_lines_only() {
        let (lines, pos, partial) = all(b"a\nbb\r\nccc");
        assert_eq!(lines, vec!["a", "bb"]);
        assert_eq!(pos, 6);
        assert!(partial);
        let (lines, pos, partial) = all(b"a\n");
        assert_eq!((lines.len(), pos, partial), (1, 2, false));
    }

    #[test]
    fn tail_matches_skip() {
        let data = b"first line\nsecond line that is long enough to pass the window size of sixty-four\nthird\n";
        let mut l = Lines::new(&data[..], 0, Vec::new());
        let mut buf = Vec::new();
        l.next_line(&mut buf).unwrap();
        l.next_line(&mut buf).unwrap();
        let (pos, tail) = (l.pos(), l.tail());
        match skip_at(&data[..], pos, &tail).unwrap() {
            Resume::Continue(mut l2) => {
                l2.next_line(&mut buf).unwrap();
                assert_eq!(buf, b"third");
            }
            Resume::Restart => panic!("should continue"),
        }
        let changed = b"first line\nsecond line that is long enough to pass the window size of sixty-fouR\nthird\n";
        assert!(matches!(
            skip_at(&changed[..], pos, &tail).unwrap(),
            Resume::Restart
        ));
        assert!(matches!(
            skip_at(&data[..10], pos, &tail).unwrap(),
            Resume::Restart
        ));
    }
}
