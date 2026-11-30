//! The `follow` check: a running `collect` must emit an item and a cursor
//! within two seconds of the source writing it, and nothing for a line that
//! is only half written.

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use timneh_adapter_kit::{Value, serde_json};

/// The most time from the source writing an item to its record and cursor.
pub const LIMIT: Duration = Duration::from_secs(2);
/// How long a half-written line is watched for a record that must not come.
const HALF_WATCH: Duration = Duration::from_millis(2500);

type Line = (Instant, Result<Value, String>);

pub struct Followed {
    /// Delay of each complete line appended, `None` when it did not arrive.
    pub delays: Vec<Option<Duration>>,
    /// Records that arrived while only half a line was written.
    pub early: usize,
    /// Delay after the half line was completed.
    pub completed: Option<Duration>,
    /// Time from closing standard input to the exit.
    pub stop: Option<Duration>,
    pub lines: Vec<Result<Value, String>>,
    pub stderr: Vec<u8>,
}

fn append(file: &Path, text: &str) -> Result<(), String> {
    let mut f = OpenOptions::new()
        .append(true)
        .open(file)
        .map_err(|_| "cannot append to the --append-to file".to_string())?;
    f.write_all(text.as_bytes())
        .map_err(|_| "cannot append to the --append-to file".to_string())?;
    f.flush()
        .map_err(|_| "cannot append to the --append-to file".to_string())
}

struct Lines {
    rx: Receiver<Line>,
    all: Vec<Result<Value, String>>,
}

impl Lines {
    /// Waits until `deadline` for a record and then a cursor; returns when
    /// the cursor arrived.
    fn record_then_cursor(&mut self, deadline: Instant) -> Option<Instant> {
        let mut seen_record = false;
        while let Some((at, v)) = self.next(deadline) {
            if let Ok(v) = &v {
                if v.get("record").is_some() {
                    seen_record = true;
                } else if seen_record && v.get("cursor").is_some() {
                    return Some(at);
                }
            }
        }
        None
    }

    /// Records that arrive before `deadline`.
    fn records_until(&mut self, deadline: Instant) -> usize {
        let mut n = 0;
        while let Some((_, v)) = self.next(deadline) {
            if v.as_ref().is_ok_and(|v| v.get("record").is_some()) {
                n += 1;
            }
        }
        n
    }

    /// Waits until no line arrived for `quiet`, at most until `deadline`.
    fn settle(&mut self, quiet: Duration, deadline: Instant) {
        loop {
            let until = (Instant::now() + quiet).min(deadline);
            if self.next(until).is_none() {
                return;
            }
        }
    }

    fn next(&mut self, deadline: Instant) -> Option<Line> {
        let wait = deadline.saturating_duration_since(Instant::now());
        match self.rx.recv_timeout(wait) {
            Ok((at, v)) => {
                self.all.push(v.clone());
                Some((at, v))
            }
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

pub fn run(
    adapter: &Path,
    input: &Value,
    file: &Path,
    line: &str,
    rounds: u32,
) -> Result<Followed, String> {
    let mut child = Command::new(adapter)
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start the adapter: {e}"))?;
    let mut stdin = child.stdin.take();
    if let Some(pipe) = stdin.as_mut() {
        let _ = writeln!(pipe, "{input}");
        let _ = pipe.flush();
    }
    let stdout = child.stdout.take().ok_or("no standard output")?;
    let (tx, rx) = channel();
    let reader = std::thread::spawn(move || {
        let mut r = BufReader::new(stdout);
        let mut buf = String::new();
        while matches!(r.read_line(&mut buf), Ok(n) if n > 0) {
            let v = serde_json::from_str::<Value>(buf.trim_end())
                .map_err(|_| "line is not JSON".to_string());
            let _ = tx.send((Instant::now(), v));
            buf.clear();
        }
    });
    let mut stderr = child.stderr.take().ok_or("no standard error")?;
    let err_thread = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v);
        v
    });
    let mut lines = Lines {
        rx,
        all: Vec::new(),
    };
    // Let it catch up and go quiet first.
    let start = Instant::now();
    lines.settle(Duration::from_millis(1000), start + Duration::from_secs(60));

    let text = |n: u32| line.replace("{n}", &n.to_string());
    let mut delays = Vec::new();
    for n in 1..=rounds {
        let t0 = Instant::now();
        append(file, &format!("{}\n", text(n)))?;
        let got = lines.record_then_cursor(t0 + LIMIT * 3);
        delays.push(got.map(|at| at - t0));
        lines.settle(
            Duration::from_millis(200),
            Instant::now() + Duration::from_secs(2),
        );
    }

    // Half a line: nothing may come until it is complete.
    let whole = text(rounds + 1);
    let cut = whole
        .char_indices()
        .map(|(i, _)| i)
        .find(|i| *i >= whole.len() / 2)
        .unwrap_or(0);
    append(file, &whole[..cut])?;
    let early = lines.records_until(Instant::now() + HALF_WATCH);
    let t0 = Instant::now();
    append(file, &format!("{}\n", &whole[cut..]))?;
    let completed = lines.record_then_cursor(t0 + LIMIT * 3).map(|at| at - t0);

    // Stop.
    lines.settle(
        Duration::from_millis(300),
        Instant::now() + Duration::from_secs(2),
    );
    drop(stdin.take());
    let closed = Instant::now();
    let deadline = closed + Duration::from_secs(10);
    let mut stop = None;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            stop = Some(closed.elapsed());
            break;
        }
        lines.next(Instant::now() + Duration::from_millis(20));
    }
    if stop.is_none() {
        // Our own child, by its handle.
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = reader.join();
    while lines.next(Instant::now()).is_some() {}
    let stderr = err_thread.join().unwrap_or_default();
    Ok(Followed {
        delays,
        early,
        completed,
        stop,
        lines: lines.all,
        stderr,
    })
}
