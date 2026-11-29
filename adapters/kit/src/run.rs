//! The program around an adapter: reads the call from the command line and
//! the input from standard input, dispatches to the trait, writes the result
//! and exits with the right status.

use std::io::{BufReader, Read};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::collect::{Collect, CollectInput, EmitError, Output};
use crate::types::{At, Capture, Manifest};
use crate::validate::DeclaredKinds;

/// How long after standard input closes the kit ends the process itself if
/// the adapter has not returned. The contract allows five seconds.
pub const STOP_GRACE: Duration = Duration::from_millis(4500);

/// A failed call. `code` is a short word such as `invalid_config`;
/// `message` is for a person and must not quote content from the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: String,
    pub message: String,
}

impl Error {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Error {
            code: code.into(),
            message: message.into(),
        }
    }

    /// The settings are wrong.
    pub fn config(message: impl Into<String>) -> Self {
        Error::new("invalid_config", message)
    }

    /// The cursor cannot be read.
    pub fn cursor(message: impl Into<String>) -> Self {
        Error::new("invalid_cursor", message)
    }

    /// The source cannot be reached.
    pub fn source(message: impl Into<String>) -> Self {
        Error::new("source_unavailable", message)
    }
}

impl From<EmitError> for Error {
    fn from(e: EmitError) -> Self {
        let code = match e {
            EmitError::Closed => "output_closed",
            EmitError::LimitReached => "limit_reached",
            EmitError::DataTooLarge(_) | EmitError::CursorTooLarge(_) => "too_large",
            EmitError::Invalid(_) => "invalid_output",
        };
        Error::new(code, e.to_string())
    }
}

/// What `read` returns.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadResult {
    Content {
        text: Option<String>,
        data: Option<Value>,
    },
    /// The path no longer exists.
    Gone,
    /// The content no longer has the stored hash.
    Changed,
}

/// Implement this, then call [`run`] from `main`.
pub trait Adapter {
    /// The base manifest `describe` prints.
    fn manifest(&self) -> Manifest;

    /// The source boundary to declare in `describe`, if known.
    fn capture(&self) -> Option<Capture> {
        None
    }

    /// Whether the source can be reached with these settings. `Err` holds
    /// the detail for a person.
    fn check(&self, config: &Value) -> Result<(), String>;

    /// Writes threads, records and cursor lines through `call`. Must write
    /// a cursor line after its last record, also when `call.stopping()`.
    fn collect(&self, call: &mut Collect) -> Result<(), Error>;

    /// Returns the content at a path a record points to. Only adapters
    /// with a durable kind need it.
    fn read(&self, _config: &Value, _at: &At) -> Result<ReadResult, Error> {
        Err(Error::new(
            "unsupported",
            "this adapter has no durable kind",
        ))
    }

    /// Reports what the owner still has to prepare on this device before
    /// the source can be read: which configured inputs are present,
    /// readable and complete, by name. `input` is the whole call object,
    /// with `config` (possibly incomplete) and any options. Must not read
    /// or return source content. Only adapters whose settings name files
    /// the owner prepares need it.
    fn ready(&self, _input: &Value) -> Result<Value, Error> {
        Err(Error::new("unsupported", "this adapter has no setup check"))
    }
}

static NAME: OnceLock<String> = OnceLock::new();

/// Writes one line for a person to standard error. Never pass content read
/// from the source: only counts, kinds of problems and positions.
pub fn log(message: impl AsRef<str>) {
    let name = NAME.get().map(String::as_str).unwrap_or("adapter");
    eprintln!("{name}: {}", message.as_ref());
}

/// Runs the adapter for the call named on the command line and exits.
pub fn run<A: Adapter>(adapter: A) -> ! {
    let manifest = adapter.manifest();
    let _ = NAME.set(manifest.name.clone());
    // The default hook prints the panic message, which can hold content
    // (a string that was being sliced, for example). Print the place only.
    panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown place".into());
        log(format!("internal error at {place}"));
    }));
    let out = Arc::new(Output::new());
    let call = std::env::args().nth(1).unwrap_or_default();
    let problems = crate::validate::manifest(&serde_json::to_value(&manifest).unwrap_or_default());
    let result = if problems.is_empty() {
        panic::catch_unwind(AssertUnwindSafe(|| {
            dispatch(&adapter, &manifest, &call, &out)
        }))
    } else {
        Ok(Err(Error::new("invalid_manifest", problems.join("; "))))
    };
    let status = match result {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => fail(&out, &e),
        Err(_) => fail(
            &out,
            &Error::new("internal", "the adapter stopped on an internal error"),
        ),
    };
    out.flush();
    std::process::exit(status)
}

fn fail(out: &Output, e: &Error) -> i32 {
    if e.code != "output_closed" {
        let _ = out.line(
            &json!({"error": {"code": e.code, "message": e.message}}),
            true,
        );
        log(format!("{}: {}", e.code, e.message));
    }
    1
}

fn dispatch<A: Adapter>(
    adapter: &A,
    manifest: &Manifest,
    call: &str,
    out: &Arc<Output>,
) -> Result<(), Error> {
    match call {
        "describe" => {
            #[derive(Serialize)]
            struct Description<'a> {
                #[serde(flatten)]
                manifest: &'a Manifest,
                #[serde(skip_serializing_if = "Option::is_none")]
                capture: Option<Capture>,
            }

            let description = Description {
                manifest,
                capture: adapter.capture(),
            };
            out.line(&description, true)?;
            Ok(())
        }
        "check" => {
            let (input, _) = read_input()?;
            let config = config_of(&input)?;
            let line = match adapter.check(&config) {
                Ok(()) => json!({"ok": true}),
                Err(detail) => json!({"ok": false, "detail": detail}),
            };
            out.line(&line, true)?;
            Ok(())
        }
        "ready" => {
            let (input, _) = read_input()?;
            config_of(&input)?;
            let report = adapter.ready(&input)?;
            if !report.is_object() {
                return Err(Error::new(
                    "invalid_output",
                    "the setup report must be a JSON object",
                ));
            }
            out.line(&report, true)?;
            Ok(())
        }
        "read" => {
            let (input, _) = read_input()?;
            let config = config_of(&input)?;
            let at = input
                .get("at")
                .ok_or_else(|| Error::new("invalid_input", "`at` is missing"))
                .and_then(|v| {
                    At::deserialize(v)
                        .map_err(|_| Error::new("invalid_input", "`at` is not a valid path object"))
                })?;
            let line = match adapter.read(&config, &at)? {
                ReadResult::Content { text, data } => {
                    let mut o = serde_json::Map::new();
                    if let Some(t) = text {
                        o.insert("text".into(), Value::String(t));
                    }
                    if let Some(d) = data {
                        o.insert("data".into(), d);
                    }
                    Value::Object(o)
                }
                ReadResult::Gone => json!({"gone": true}),
                ReadResult::Changed => json!({"changed": true}),
            };
            out.line(&line, true)?;
            Ok(())
        }
        "collect" => {
            let (input, rest) = read_input()?;
            let parsed = CollectInput::parse(&input).map_err(|m| Error::new("invalid_input", m))?;
            let stop = Arc::new(AtomicBool::new(false));
            watch_stdin(rest, stop.clone(), out.clone());
            let kinds =
                DeclaredKinds::from_manifest(&serde_json::to_value(manifest).unwrap_or_default());
            let mut c = Collect::new(parsed, out.clone(), stop, kinds);
            adapter.collect(&mut c)?;
            let s = out.0.lock().unwrap_or_else(|e| e.into_inner());
            if s.broken {
                return Err(EmitError::Closed.into());
            }
            if s.cursors == 0 || !s.last_was_cursor && c.written() > 0 {
                drop(s);
                return Err(Error::new(
                    "no_cursor",
                    "collect returned without a cursor line after its last record",
                ));
            }
            Ok(())
        }
        "" | "help" | "--help" | "-h" => {
            eprintln!(
                "usage: {} describe | check | collect | read | ready",
                manifest.name
            );
            eprintln!(
                "The input of check, collect, read and ready is one JSON object on standard input."
            );
            Err(Error::new("invalid_call", "no call was named"))
        }
        _ => Err(Error::new(
            "invalid_call",
            "the call must be describe, check, collect, read or ready",
        )),
    }
}

fn config_of(input: &Value) -> Result<Value, Error> {
    match input.get("config") {
        None | Some(Value::Null) => Ok(json!({})),
        Some(c @ Value::Object(_)) => Ok(c.clone()),
        Some(_) => Err(Error::new("invalid_input", "`config` must be an object")),
    }
}

type Rest = BufReader<std::io::Stdin>;

/// Reads one JSON object from standard input without waiting for the end
/// of the stream, and returns the reader for the rest.
fn read_input() -> Result<(Value, Rest), Error> {
    let mut reader = BufReader::new(std::io::stdin());
    let mut de = serde_json::Deserializer::from_reader(&mut reader);
    let v = Value::deserialize(&mut de).map_err(|e| {
        let why = if e.is_eof() {
            "standard input ended before a JSON object"
        } else {
            "standard input is not a JSON object"
        };
        Error::new("invalid_input", why)
    })?;
    if !v.is_object() {
        return Err(Error::new(
            "invalid_input",
            "the input must be a JSON object",
        ));
    }
    Ok((v, reader))
}

/// Sets `stop` when standard input closes, and ends the process if the
/// adapter has not returned within [`STOP_GRACE`] after that.
fn watch_stdin(mut rest: Rest, stop: Arc<AtomicBool>, out: Arc<Output>) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match rest.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        stop.store(true, Ordering::SeqCst);
        std::thread::sleep(STOP_GRACE);
        // Still running: the adapter did not return in time.
        let status = {
            let s = out.0.lock().unwrap_or_else(|e| e.into_inner());
            if s.last_was_cursor { 0 } else { 2 }
        };
        log("stopped: the adapter did not finish within the grace period");
        if status != 0 {
            let _ = out.line(
                &json!({"error": {"code": "stopped", "message": "stopped before the adapter wrote a final cursor"}}),
                true,
            );
        }
        out.flush();
        std::process::exit(status);
    });
}
