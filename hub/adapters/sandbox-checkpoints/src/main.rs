//! A source for progress that a sandbox task explicitly saves on its own disk.
mod directory;
mod store;

use std::ffi::{OsStr, OsString};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, Manifest, Needs, PROTOCOL, Projects, Record,
    Role, RunsOn, StartedBy, Suggests, Thread, Value, json, normal_project,
};

const HELP: &str = "Usage: timneh-adapter-sandbox-checkpoints record [--no-record] [--folder ABSOLUTE_PATH] [--task ID] [--checkpoint ID] [--title TITLE] [--project REPOSITORY]\nPipe one selected progress note on stdin. Use --no-record to skip this note before opening the journal.\n";
const INVALID_OPTIONS: &str = "invalid record options; use record --help";

fn record(args: impl Iterator<Item = OsString>) -> Result<(), &'static str> {
    let args: Vec<_> = args.collect();
    // Refusal takes precedence over every save option and all source reads.
    if args.iter().any(|arg| arg == "--no-record") {
        println!("Checkpoint skipped.");
        return Ok(());
    }
    let mut opts = std::collections::BTreeMap::new();
    let mut args = args
        .into_iter()
        .map(|arg| arg.into_string().map_err(|_| INVALID_OPTIONS));
    while let Some(flag) = args.next().transpose()? {
        if flag == "--help" {
            print!("{HELP}");
            return Ok(());
        }
        if !["--task", "--checkpoint", "--title", "--project", "--folder"].contains(&flag.as_str())
            || opts.contains_key(&flag)
        {
            return Err(INVALID_OPTIONS);
        }
        let value = args.next().transpose()?.ok_or("missing option value")?;
        opts.insert(flag, value);
    }
    let task = opts.remove("--task");
    let checkpoint = opts.remove("--checkpoint");
    if task
        .iter()
        .chain(&checkpoint)
        .any(|id| !store::identifier(id))
    {
        return Err(
            "task and checkpoint identifiers must be 1 to 80 letters, digits, dots, dashes or underscores, starting with a letter or digit",
        );
    }
    let title = opts.remove("--title");
    if title.as_ref().is_some_and(|s| {
        s.trim().is_empty() || s.chars().count() > 500 || s.chars().any(char::is_control)
    }) {
        return Err("use a single-line title of 1 to 500 characters");
    }
    let project = match opts.remove("--project") {
        Some(raw) => Some(normal_project(&raw).ok_or("use a repository address for --project")?),
        None => std::env::current_dir()
            .ok()
            .and_then(|dir| Projects::new().of_folder(dir.to_str()?)),
    };
    let folder = store::folder(opts.get("--folder").map(String::as_str))?;
    if std::io::stdin().is_terminal() {
        return Err("pipe the selected note on standard input");
    }
    let mut input = String::new();
    std::io::stdin()
        .take(store::MAX_BYTES as u64 + 1)
        .read_to_string(&mut input)
        .map_err(|_| "stdin must contain a UTF-8 progress note")?;
    let text = input.trim();
    if text.is_empty() || input.len() > store::MAX_BYTES || text.contains('\0') {
        return Err("provide a nonempty note of at most 96,000 bytes");
    }
    let (key, seq) = store::save(
        &folder,
        task,
        checkpoint,
        store::Note {
            text: text.into(),
            title,
            project,
        },
    )?;
    println!("Saved locally: {key} (sequence {seq}).");
    Ok(())
}

struct Checkpoints;

fn configured_folder(config: &Value) -> Result<PathBuf, &'static str> {
    let settings = config.as_object().ok_or("config must be an object")?;
    if settings.keys().any(|k| k != "folder") {
        return Err("unknown checkpoint setting");
    }
    let folder = settings
        .get("folder")
        .map(|v| v.as_str().ok_or("folder must be a path"))
        .transpose()?;
    store::folder(folder)
}

fn position(cursor: Option<&str>) -> Result<(String, i64), Error> {
    // The collector holds an empty cursor until the final part of a first upload.
    if matches!(cursor, None | Some("" | "empty")) {
        return Ok((String::new(), 0));
    }
    let (id, seq) = cursor
        .and_then(|s| s.split_once(':'))
        .ok_or_else(|| Error::cursor("invalid checkpoint cursor"))?;
    let seq = seq
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| Error::cursor("invalid checkpoint cursor"))?;
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::cursor("invalid checkpoint cursor"));
    }
    Ok((id.into(), seq))
}

fn batch(
    dir: &Path,
    call: &mut Collect,
    journal: &mut String,
    last: &mut i64,
) -> Result<bool, Error> {
    let Some(dir) = store::directory(dir).map_err(Error::source)? else {
        return Ok(false);
    };
    let Some((current, entries)) = store::snapshot(&dir).map_err(Error::source)? else {
        return Ok(false);
    };
    if *journal != current {
        *journal = current;
        *last = 0;
    }
    for entry in entries {
        if entry.seq <= *last {
            continue;
        }
        if call.stopping() || call.full() {
            return Ok(true);
        }
        let saved = entry.read().map_err(Error::source)?;
        let mut thread = Thread::new(
            format!("sandbox/{journal}/{}", entry.task),
            StartedBy::Person,
        );
        thread.title = Some(saved.thread_title);
        thread.client = Some("Sandbox".into());
        thread.project = saved.note.project;
        call.thread(&thread)?;
        let mut record = Record::message(
            entry.key(journal),
            Role::Agent,
            format!("Self-reported sandbox checkpoint\n{}", saved.note.text),
        )
        .thread(thread.key)
        .seq(entry.seq);
        record.occurred_at = Some(saved.occurred_at);
        call.record(record)?;
        *last = entry.seq;
    }
    Ok(false)
}

impl Adapter for Checkpoints {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "sandbox-checkpoints".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Sandbox checkpoints".into(),
            reads: "Progress notes explicitly saved by tasks in a sandbox.".into(),
            runs_on: RunsOn::Device,
            needs: Needs {
                paths: vec!["the local checkpoint folder".into()],
                ..Needs::default()
            },
            kinds: vec![KindSpec {
                kind: Kind::Message,
                durable: false,
                schema: None,
            }],
            suggests: Suggests {
                profile: Some("Sessions".into()),
                ..Suggests::default()
            },
            config: json!({"type":"object","properties":{"folder":{"type":"string","description":"The absolute path of the private checkpoint folder"}},"additionalProperties":false}),
            backfill: true,
            follow: true,
            since: false,
        }
    }
    fn capture(&self) -> Option<Capture> {
        Some(Capture::ExplicitCheckpoint)
    }
    fn check(&self, config: &Value) -> Result<(), String> {
        let folder = configured_folder(config)?;
        store::directory(&folder).map(|_| ()).map_err(String::from)
    }
    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let dir = configured_folder(&call.config).map_err(Error::config)?;
        let (mut journal, mut last) = position(call.cursor.as_deref())?;
        let mut first = true;
        loop {
            let before = (journal.clone(), last);
            let more = batch(&dir, call, &mut journal, &mut last)?;
            if first || before != (journal.clone(), last) || call.stopping() {
                let cursor = if journal.is_empty() {
                    "empty".into()
                } else {
                    format!("{journal}:{last}")
                };
                call.cursor(&cursor, more)?;
            }
            first = false;
            if !call.follow || call.stopping() {
                return Ok(());
            }
            if !more && !call.wait(Duration::from_millis(500)) {
                return Ok(());
            }
        }
    }
}

// The separately installed archive engine owns final-output slots. Progress
// notes and the adapter protocol never open those slots or read output bytes.
fn output_handoff(
    command: &OsStr,
    args: impl Iterator<Item = OsString>,
) -> Result<(), &'static str> {
    let executable = std::env::var_os("TIMNEH_ARCHIVE_BINARY")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            let mut path = std::env::current_exe().ok()?;
            path.set_file_name(format!("timneh-archive{}", std::env::consts::EXE_SUFFIX));
            Some(path)
        })
        .ok_or("the optional Timneh archive engine is unavailable")?;
    let status = std::process::Command::new(executable)
        .arg(command)
        .args(args)
        .status()
        .map_err(|_| "the optional Timneh archive engine is unavailable")?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let result = match command.as_deref().and_then(OsStr::to_str) {
        Some("record") => record(args),
        Some(
            command @ ("begin-output" | "write-output" | "seal-output" | "archive-output"
            | "pin-output" | "unpin-output"),
        ) => output_handoff(OsStr::new(command), args),
        _ => timneh_adapter_kit::run(Checkpoints),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
