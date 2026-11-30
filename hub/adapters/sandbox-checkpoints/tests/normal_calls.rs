use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use timneh_adapter_kit::{Value, json, serde_json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_timneh-adapter-sandbox-checkpoints");

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        Fixture(std::env::temp_dir().join(format!(
            "timneh-checkpoints-{:016x}",
            u64::from_le_bytes(random)
        )))
    }
    fn writer(&self, args: &[&str]) -> Command {
        let mut command = Command::new(PROGRAM);
        command
            .arg("record")
            .arg("--folder")
            .arg(&self.0)
            .args(args)
            .current_dir(std::env::temp_dir());
        command
    }
    fn write(&self, args: &[&str], note: &str) -> Output {
        let mut child = self
            .writer(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(note.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn refuse(&self, args: &[&str], note: &str) -> Output {
        let (mut unread, mut input) = std::io::pipe().unwrap();
        input.write_all(note.as_bytes()).unwrap();
        drop(input);
        let out = self
            .writer(args)
            .stdin(unread.try_clone().unwrap())
            .output()
            .unwrap();
        let mut remaining = String::new();
        unread.read_to_string(&mut remaining).unwrap();
        assert_eq!(remaining, note);
        assert!(out.status.success());
        assert_eq!(out.stdout, b"Checkpoint skipped.\n");
        assert!(out.stderr.is_empty());
        out
    }
    fn call(&self, name: &str, data: &Value) -> Output {
        let mut child = Command::new(PROGRAM)
            .arg(name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(input, "{data}").unwrap();
        child.wait_with_output().unwrap()
    }
    fn collect_output(&self, cursor: Value, limit: u64) -> Output {
        let out = self.call(
            "collect",
            &json!({"config":{"folder":self.0},"cursor":cursor,"limit":limit,"follow":false}),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn collect(&self, cursor: Value, limit: u64) -> Vec<Value> {
        String::from_utf8(self.collect_output(cursor, limit).stdout)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
    fn journal_bytes(&self) -> BTreeMap<OsString, Vec<u8>> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            })
            .collect()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn describe_declares_explicit_checkpoint_capture() {
    let output = Command::new(PROGRAM).arg("describe").output().unwrap();
    assert!(output.status.success());
    let manifest: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(manifest["capture"], "explicit_checkpoint");
}

#[test]
fn no_record_skips_one_note_before_reading_stdin_or_touching_the_journal() {
    const CANARY: &str = "synthetic-refused-checkpoint-canary";
    let dir = Fixture::new();
    let fresh_refusal = dir.refuse(&["--no-record"], CANARY);
    assert!(!dir.0.exists());
    let empty = dir.collect_output(Value::Null, 10);
    let cursor: Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(cursor, json!({"cursor":"empty","more":false}));
    assert!(!dir.0.exists());

    let named = ["--task", "release", "--checkpoint", "review"];
    let note = "Accepted release progress.";
    let receipt = dir.write(&named, note);
    assert!(receipt.status.success());
    let saved = dir.journal_bytes();
    let before = dir.collect(Value::Null, 10);
    let cursor = before.last().unwrap()["cursor"].clone();
    let skipped = dir.refuse(
        &[
            "--task",
            "release",
            "--checkpoint",
            "review",
            "--title",
            CANARY,
            "--project",
            "example.com/team/repo",
            "--no-record",
        ],
        CANARY,
    );
    assert_eq!(saved, dir.journal_bytes());
    let retry = dir.write(&named, note);
    assert!(retry.status.success());
    assert_eq!(receipt.stdout, retry.stdout);
    let conflict = dir.write(&named, "Different accepted progress.");
    assert!(!conflict.status.success());
    assert_eq!(saved, dir.journal_bytes());

    let incremental = dir.collect_output(cursor.clone(), 10);
    assert_eq!(
        serde_json::from_slice::<Value>(&incremental.stdout).unwrap(),
        json!({"cursor":cursor,"more":false})
    );
    let replay = dir.collect_output(Value::Null, 10);
    // An interrupted first upload can leave the node's cursor as an empty
    // string. Replay the covered records so the node can deduplicate keys.
    let interrupted_replay = dir.collect_output(json!(""), 10);
    assert_eq!(interrupted_replay.stdout, replay.stdout);
    assert_eq!(
        serde_json::Deserializer::from_slice(&replay.stdout)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        before
    );
    for output in [
        fresh_refusal,
        empty,
        skipped,
        incremental,
        replay,
        interrupted_replay,
    ] {
        assert!(!String::from_utf8_lossy(&output.stdout).contains(CANARY));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(CANARY));
    }
}

#[test]
fn recording_and_collecting_are_separate_replayable_calls() {
    let dir = Fixture::new();
    let empty = dir.collect(Value::Null, 10);
    assert_eq!(empty[0]["cursor"], "empty");
    assert!(!dir.0.exists());
    let named = ["--task", "release", "--checkpoint", "review"];
    let note = "Release review\nVerify the full result.";
    let first = dir.write(&named, note);
    assert!(first.status.success());
    assert_eq!(first.stdout, dir.write(&named, note).stdout);
    assert!(!dir.write(&named, "different").status.success());
    assert!(
        dir.write(&["--task", "other"], "Other progress")
            .status
            .success()
    );
    assert!(
        dir.write(&["--task", "release"], "Next step")
            .status
            .success()
    );
    let page = dir.collect(empty[0]["cursor"].clone(), 1);
    assert_eq!(page[0]["thread"]["title"], "Release review");
    let journal = std::fs::read_to_string(dir.0.join(".journal")).unwrap();
    assert_eq!(
        page[1]["record"]["thread"],
        format!("sandbox/{journal}/release")
    );
    assert!(page[1]["record"]["text"].as_str().unwrap().ends_with(note));
    assert_eq!(page[2]["more"], true);
    let next = dir.collect(page[2]["cursor"].clone(), 10);
    assert_eq!(next[0]["thread"]["title"], "Other progress");
    assert_eq!(
        next[1]["record"]["thread"],
        format!("sandbox/{journal}/other")
    );
    assert_eq!(next[2]["thread"]["title"], "Release review");
    assert_eq!(next[3]["record"]["seq"], 3);
    let replay = dir.collect(Value::Null, 10);
    assert_eq!(page[1]["record"], replay[1]["record"]);
    let cursor = next.last().unwrap()["cursor"].clone();
    assert_eq!(
        dir.collect(cursor.clone(), 10),
        vec![json!({"cursor":cursor,"more":false})]
    );
}

#[test]
fn simultaneous_writers_keep_distinct_notes_and_one_default_task() {
    let dir = Fixture::new();
    std::thread::scope(|scope| {
        for i in 0..12 {
            let d = &dir;
            scope.spawn(move || {
                assert!(d.write(&[], "Repeated note").status.success());
                assert!(d.write(&[], &format!("Separate {i}")).status.success());
            });
        }
    });
    let rows = dir.collect(Value::Null, 100);
    let records: Vec<_> = rows.iter().filter_map(|v| v.get("record")).collect();
    assert_eq!(records.len(), 13);
    assert_eq!(
        records
            .iter()
            .map(|r| r["thread"].as_str().unwrap())
            .collect::<BTreeSet<_>>()
            .len(),
        1
    );
    assert!(records.iter().enumerate().all(|(i, r)| r["seq"] == i + 1));
}

#[test]
fn replacing_a_journal_starts_new_threads_with_the_same_named_task() {
    let dir = Fixture::new();
    let archived = Fixture::new();
    let args = ["--task", "import", "--checkpoint", "first"];
    assert!(dir.write(&args, "First workspace").status.success());
    let before = dir.collect(Value::Null, 10);
    std::fs::rename(&dir.0, &archived.0).unwrap();
    assert!(dir.write(&args, "Second workspace").status.success());
    let after = dir.collect(before[2]["cursor"].clone(), 10);
    assert_ne!(before[1]["record"]["key"], after[1]["record"]["key"]);
    assert_ne!(before[0]["thread"]["key"], after[0]["thread"]["key"]);
    assert_eq!(after[0]["thread"]["key"], after[1]["record"]["thread"]);
    assert_eq!(after[0]["thread"]["title"], "Second workspace");
    assert_eq!(before[1]["record"]["seq"], 1);
    assert_eq!(after[1]["record"]["seq"], 1);
}

#[cfg(unix)]
fn assert_rejected(dir: &Fixture) {
    assert!(!dir.write(&[], "Another note").status.success());
    let config = json!({"config":{"folder":dir.0}});
    let check = dir.call("check", &config);
    assert!(check.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&check.stdout).unwrap()["ok"],
        false
    );
    let collected = dir.call("collect", &config);
    assert!(!collected.status.success());
    assert!(
        serde_json::from_slice::<Value>(&collected.stdout)
            .unwrap()
            .get("error")
            .is_some()
    );
}

#[cfg(unix)]
#[test]
fn public_or_linked_journal_directories_are_rejected_by_readers_and_writers() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = Fixture::new();
    std::fs::create_dir(&dir.0).unwrap();
    std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert_rejected(&dir);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    let target = Fixture::new();
    assert!(target.write(&[], "Original note").status.success());
    let original = target.collect(Value::Null, 10);
    let link = Fixture::new();
    symlink(&target.0, &link.0).unwrap();
    assert_rejected(&link);
    for suffix in ["/", "/."] {
        let mut alias = link.0.as_os_str().to_owned();
        alias.push(suffix);
        // The original fixture already owns these alternate spellings.
        let alias = std::mem::ManuallyDrop::new(Fixture(alias.into()));
        assert_rejected(&alias);
    }
    assert_eq!(original, target.collect(Value::Null, 10));
}

#[cfg(unix)]
#[test]
fn linked_journal_and_lock_files_are_rejected_by_readers_and_writers() {
    use std::os::unix::fs::symlink;
    for name in [".journal", ".lock"] {
        let dir = Fixture::new();
        let other = Fixture::new();
        assert!(dir.write(&[], "First note").status.success());
        assert!(other.write(&[], "Separate note").status.success());
        let original = other.collect(Value::Null, 10);
        let path = dir.0.join(name);
        std::fs::rename(&path, dir.0.join("preserved")).unwrap();
        symlink(other.0.join(name), &path).unwrap();
        assert_rejected(&dir);
        assert_eq!(original, other.collect(Value::Null, 10));
    }
}

#[cfg(unix)]
#[test]
fn replacing_a_journal_while_collect_is_streaming_preserves_record_provenance() {
    use std::io::{BufRead, BufReader};
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let current = Fixture::new();
    let replacement = Fixture::new();
    let archived = Fixture::new();
    // The first record is larger than the output socket buffers, so collect
    // cannot have read the next file before the test moves the directory.
    for (dir, text) in [(&current, "Original"), (&replacement, "Replacement")] {
        for id in ["one", "two", "three"] {
            assert!(
                dir.write(
                    &["--task", "work", "--checkpoint", id],
                    &format!("{text} {id}\n{}", "x".repeat(80_000))
                )
                .status
                .success()
            );
        }
    }
    let (reader, writer) = UnixStream::pair().unwrap();
    let size: libc::c_int = 2048;
    for (socket, option) in [(&writer, libc::SO_SNDBUF), (&reader, libc::SO_RCVBUF)] {
        // setsockopt reads an initialized integer and borrows this socket.
        let result = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                (&size as *const libc::c_int).cast(),
                std::mem::size_of_val(&size) as _,
            )
        };
        assert_eq!(result, 0);
    }
    reader
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut child = Command::new(PROGRAM)
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!({"config":{"folder":current.0},"follow":false})
    )
    .unwrap();
    let mut lines = BufReader::new(reader).lines();
    let first: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(first["thread"]["title"], "Original one");
    std::fs::rename(&current.0, &archived.0).unwrap();
    std::fs::rename(&replacement.0, &current.0).unwrap();
    let rest: Vec<Value> = lines
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    let records: Vec<_> = rest.iter().filter_map(|v| v.get("record")).collect();
    assert_eq!(records.len(), 3);
    for record in records {
        assert_eq!(record["thread"], first["thread"]["key"]);
        assert!(record["text"].as_str().unwrap().contains("\nOriginal "));
    }
    let next = current.collect(rest.last().unwrap()["cursor"].clone(), 10);
    assert_ne!(first["thread"]["key"], next[0]["thread"]["key"]);
    assert_eq!(next[0]["thread"]["title"], "Replacement one");
}
