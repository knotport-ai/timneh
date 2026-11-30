//! Running an adapter once and capturing what it wrote.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use timneh_adapter_kit::Value;

/// When to close the adapter's standard input.
#[derive(Clone, Copy)]
pub enum Close {
    /// Right after the input object: for `check` and `read`.
    AfterInput,
    /// Only once the adapter has exited (a normal `collect`).
    AtExit,
    /// After this long, to test stopping.
    After(Duration),
}

/// What one call produced.
pub struct Outcome {
    pub status: Option<i32>,
    pub lines: Vec<Result<Value, String>>,
    pub stdout_bytes: u64,
    pub stderr: Vec<u8>,
    pub elapsed: Duration,
    /// Time from closing standard input to the exit, when it was closed early.
    pub stop_to_exit: Option<Duration>,
    pub timed_out: bool,
    /// Bytes after the last newline of standard output.
    pub unterminated: bool,
}

fn kill(child: &mut Child) {
    // Our own child only, by its handle.
    let _ = child.kill();
    let _ = child.wait();
}

pub fn call(
    adapter: &Path,
    name: &str,
    input: Option<&Value>,
    close: Close,
    timeout: Duration,
) -> Result<Outcome, String> {
    let started = Instant::now();
    let mut child = Command::new(adapter)
        .arg(name)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start the adapter: {e}"))?;
    let mut stdin = child.stdin.take();
    if let (Some(pipe), Some(v)) = (stdin.as_mut(), input) {
        let mut text = v.to_string();
        text.push('\n');
        // An adapter may exit before reading; a broken pipe is its answer.
        let _ = pipe.write_all(text.as_bytes());
        let _ = pipe.flush();
    }
    if matches!(close, Close::AfterInput) {
        stdin = None;
    }

    let stdout = child.stdout.take().ok_or("no standard output")?;
    let (tx, rx) = mpsc::channel();
    let out_thread = std::thread::spawn(move || {
        let mut r = BufReader::with_capacity(1 << 16, stdout);
        let mut lines = Vec::new();
        let mut bytes = 0u64;
        let mut unterminated = false;
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    bytes += n as u64;
                    if buf.last() != Some(&b'\n') {
                        unterminated = true;
                    }
                    let parsed = match std::str::from_utf8(&buf) {
                        Err(_) => Err("line is not UTF-8".to_string()),
                        Ok(s) => timneh_adapter_kit::serde_json::from_str::<Value>(
                            s.trim_end_matches(['\n', '\r']),
                        )
                        .map_err(|_| "line is not JSON".to_string()),
                    };
                    lines.push(parsed);
                    let _ = tx.send(());
                }
            }
        }
        (lines, bytes, unterminated)
    });
    let mut stderr = child.stderr.take().ok_or("no standard error")?;
    let err_thread = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v);
        v
    });

    let mut closed_at = None;
    let mut timed_out = false;
    let status = loop {
        if let Close::After(d) = close
            && stdin.is_some()
            && started.elapsed() >= d
        {
            stdin = None;
            closed_at = Some(Instant::now());
        }
        match child.try_wait() {
            Ok(Some(s)) => break s.code(),
            Ok(None) => {}
            Err(e) => return Err(format!("cannot wait for the adapter: {e}")),
        }
        if started.elapsed() > timeout {
            timed_out = true;
            kill(&mut child);
            break None;
        }
        let _ = rx.recv_timeout(Duration::from_millis(20));
    };
    let exited = Instant::now();
    drop(stdin);
    let (lines, stdout_bytes, unterminated) = out_thread.join().map_err(|_| "reader failed")?;
    let stderr = err_thread.join().map_err(|_| "reader failed")?;
    Ok(Outcome {
        status,
        lines,
        stdout_bytes,
        stderr,
        elapsed: exited - started,
        stop_to_exit: closed_at.map(|c| exited - c),
        timed_out,
        unterminated,
    })
}
