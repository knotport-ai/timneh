#![cfg(unix)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use timneh_adapter_kit::{Value, json, serde_json, time};

#[test]
fn both_jsonl_adapters_declare_host_history() {
    for binary in [
        env!("CARGO_BIN_EXE_timneh-adapter-jsonl-sessions"),
        env!("CARGO_BIN_EXE_timneh-adapter-jsonl-local-sessions"),
    ] {
        let output = Command::new(binary).arg("describe").output().unwrap();
        assert!(output.status.success());
        let manifest: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(manifest["capture"], "host_history");
    }
}

struct Storage(PathBuf);

impl Storage {
    fn new(case: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "timneh-jsonl-fixture-{}-{case}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn message(&self, relative: &str, id: &str, text: &str, at: i64) -> PathBuf {
        let path = self.0.join("projects").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();
        writeln!(
            file,
            "{}",
            json!({
                "type": "message",
                "id": id,
                "role": "user",
                "content": text,
                "timestamp": at
            })
        )
        .unwrap();
        path
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn collect(config: &Value, cursor: Option<String>) -> (Vec<String>, String) {
    let (records, cursor) = collect_rows(config, cursor);
    let mut records: Vec<_> = records
        .iter()
        .map(|row| row["text"].as_str().unwrap().to_owned())
        .collect();
    records.sort();
    (records, cursor)
}

fn collect_rows(config: &Value, cursor: Option<String>) -> (Vec<Value>, String) {
    let (rows, cursor) = output(
        env!("CARGO_BIN_EXE_timneh-adapter-jsonl-local-sessions"),
        config,
        cursor,
    );
    let records = rows.iter().filter_map(|row| row.get("record").cloned());
    (records.collect(), cursor)
}

fn output(program: &str, config: &Value, cursor: Option<String>) -> (Vec<Value>, String) {
    let mut child = Command::new(program)
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!({
            "config": config,
            "cursor": cursor
        })
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    drop(input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let mut rows = Vec::new();
    let mut cursor = None;
    for line in String::from_utf8(output.stdout).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        if let Some(pos) = row["cursor"].as_str() {
            cursor = Some(pos.to_owned());
        } else {
            rows.push(row);
        }
    }
    (rows, cursor.unwrap())
}

#[test]
fn transcript_places_cover_local_and_cached_chats_and_refresh_existing_keys() {
    let storage = Storage::new("workspace");
    for (path, cwd) in [
        ("local/visible.jsonl", "/workspace/local"),
        ("cloud/user-test/cached.jsonl", "/sandbox/workspace"),
        ("unknown/missing.jsonl", "relative/workspace"),
    ] {
        let message = json!({"type": "message", "id": "first", "role": "user",
                             "content": path, "cwd": cwd});
        storage.file(&format!("projects/{path}"), &format!("{message}\n"));
    }
    let config = json!({"folder": storage.0, "history": "all"});
    let program = env!("CARGO_BIN_EXE_timneh-adapter-jsonl-local-sessions");
    let (first, cursor) = output(program, &config, None);
    for (title, place) in [
        ("local/visible.jsonl", json!("/workspace/local")),
        ("cloud/user-test/cached.jsonl", json!("/sandbox/workspace")),
        ("unknown/missing.jsonl", Value::Null),
    ] {
        let thread = first
            .iter()
            .find(|row| row["thread"]["title"] == title)
            .unwrap();
        assert_eq!(thread["thread"]["place"], place);
        assert!(thread["thread"]["project"].is_null());
    }

    let mut legacy: Value = serde_json::from_str(&cursor).unwrap();
    legacy.as_object_mut().unwrap().remove("x");
    let (refreshed, cursor) = output(program, &config, Some(legacy.to_string()));
    assert_eq!(refreshed.len(), 2);
    for row in refreshed {
        let current = first
            .iter()
            .find(|original| original["thread"]["key"] == row["thread"]["key"])
            .unwrap();
        assert_eq!(
            row,
            json!({"thread": {"key": current["thread"]["key"],
                                          "place": current["thread"]["place"]}})
        );
    }
    assert!(output(program, &config, Some(cursor)).0.is_empty());

    let config = json!({"folder": storage.0, "only_mapped": true, "workspaces": {
        "local": {"place": "/explicit/mapping", "project": "git.example.com/team/example"}
    }});
    let (mapped, _) = output(
        env!("CARGO_BIN_EXE_timneh-adapter-jsonl-sessions"),
        &config,
        None,
    );
    let thread = mapped.iter().find_map(|row| row.get("thread")).unwrap();
    assert_eq!(thread["place"], "/explicit/mapping");
    assert_eq!(thread["project"], "git.example.com/team/example");
}

#[test]
fn discovers_new_local_chats_and_resumes_without_collecting_old_or_cached_chats() {
    let storage = Storage::new("future");
    let historical_time = time::now_ms();
    storage.message("existing/old.jsonl", "old", "old chat", historical_time);
    let enrollment = time::now_ms();
    let config = json!({
        "folder": storage.0,
        "created_after_ms": enrollment,
        "exclude_workspaces": ["preapproved"],
    });
    let (records, cursor) = collect(&config, None);
    assert!(records.is_empty());

    // Ensure a strict ordering even when the filesystem rounds to milliseconds.
    thread::sleep(Duration::from_millis(5));
    let at = time::now_ms();
    storage.message("existing/old.jsonl", "append", "old chat edited", at);
    storage.message(
        "existing/copied.jsonl",
        "copy",
        "historical copy",
        enrollment - 1,
    );
    storage.message("existing/copied.jsonl", "append", "copy edited", at);
    storage.message(
        "existing/new.jsonl",
        "new",
        "new chat in existing workspace",
        at,
    );
    let fresh = storage.message("new-workspace/fresh.jsonl", "new", "new workspace chat", at);
    storage.message(
        "cloud/user-fixture/session.jsonl",
        "cache",
        "cloud cache",
        at,
    );
    storage.message("cloud/direct.jsonl", "cache", "direct cloud cache", at);
    storage.message("cache/direct.jsonl", "cache", "unrelated cache", at);
    storage.message(
        "preapproved/direct.jsonl",
        "seen",
        "covered by prior source",
        at,
    );
    storage.message(
        "new-workspace/nested/cached.jsonl",
        "cache",
        "nested cache",
        at,
    );
    symlink(fresh, storage.0.join("projects/existing/linked.jsonl")).unwrap();
    symlink(
        storage.0.join("projects/new-workspace"),
        storage.0.join("projects/folder-link"),
    )
    .unwrap();

    let (records, cursor) = collect(&config, Some(cursor));
    assert_eq!(
        records,
        ["new chat in existing workspace", "new workspace chat"]
    );

    storage.message(
        "new-workspace/fresh.jsonl",
        "reply",
        "later message",
        time::now_ms(),
    );
    let (records, cursor) = collect(&config, Some(cursor));
    assert_eq!(records, ["later message"]);
    assert!(collect(&config, Some(cursor)).0.is_empty());
}

#[test]
fn imports_history_mirrors_and_native_context_and_follows_changes() {
    let storage = Storage::new("history");
    let at = 1_760_000_000_000_i64;
    storage.message("existing/chat.jsonl", "old", "previous local chat", at);
    storage.message(
        "cloud/user-open/session.jsonl",
        "mirror",
        "stored mirror chat",
        at,
    );
    storage.message(
        "cloud/user-covered/session.jsonl",
        "covered",
        "already covered mirror",
        at,
    );
    storage.message(
        "covered/session.jsonl",
        "covered",
        "already covered local chat",
        at,
    );
    storage.message(
        "cloud/direct.jsonl",
        "direct",
        "already covered top level mirror",
        at,
    );
    storage.message("cache/unrelated.jsonl", "outside", "unrelated cache", at);
    storage.message("existing/updates.ndjson", "outside", "update journal", at);
    storage.file(
        "memory/fixture_memory.md",
        "# Saved note\n\nFixture preference",
    );
    storage.file("memory/fixture_memory.md.bak", "Memory backup");
    let task_file = "tasks/bucket/task.json";
    storage.file(
        task_file,
        &json!({
            "id": "fixture",
            "subject": "Review migration",
            "description": "Confirm the expected record count",
            "status": "pending",
            "createdAt": at,
            "updatedAt": at,
            "other": "unrecognized field"
        })
        .to_string(),
    );
    storage.file(
        "tasks/bucket/index.json",
        r#"{"subject":"unrelated JSON","status":"pending"}"#,
    );
    let config = json!({
        "folder": storage.0,
        "history": "all",
        "exclude_workspaces": ["covered", "cloud", "cloud/user-covered"]
    });
    let (records, cursor) = collect(&config, None);
    assert_eq!(
        records,
        [
            "# Saved note\n\nFixture preference",
            "Review migration\n\nStatus: pending\n\nConfirm the expected record count",
            "previous local chat",
            "stored mirror chat",
        ]
    );

    thread::sleep(Duration::from_millis(5));
    storage.message(
        "existing/chat.jsonl",
        "new",
        "new message in old chat",
        at + 1,
    );
    storage.message("fresh/chat.jsonl", "new", "new workspace chat", at + 1);
    storage.file(
        task_file,
        &json!({
            "id": "fixture",
            "subject": "Review migration",
            "description": "Confirm the expected record count",
            "status": "completed",
            "createdAt": at,
            "updatedAt": at + 1
        })
        .to_string(),
    );
    let (records, cursor) = collect(&config, Some(cursor));
    assert_eq!(
        records,
        [
            "Review migration\n\nStatus: completed\n\nConfirm the expected record count",
            "new message in old chat",
            "new workspace chat",
        ]
    );
    assert!(collect(&config, Some(cursor)).0.is_empty());

    let (records, _) = collect(
        &json!({
            "folder": storage.0,
            "history": "all",
            "include_chats": false
        }),
        None,
    );
    assert_eq!(
        records,
        [
            "# Saved note\n\nFixture preference",
            "Review migration\n\nStatus: completed\n\nConfirm the expected record count",
        ]
    );
}

#[test]
fn recognizes_fresh_storage_and_emits_a_bounded_large_memory() {
    let storage = Storage::new("fresh");
    let text = format!("# Long note\n\n{}", "\u{1f426}".repeat(270_000));
    storage.file("memory/fixture_memory.md", &text);
    let config = json!({"folder": storage.0, "history": "all"});

    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-jsonl-local-sessions"))
        .arg("check")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{}", json!({"config": config})).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );

    let (records, cursor) = collect_rows(&config, None);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["truncated"], true);
    assert_eq!(
        records[0]["text"].as_str().unwrap().chars().count(),
        timneh_adapter_kit::MAX_TEXT_CHARS
    );

    storage.message(
        "first/chat.jsonl",
        "hello",
        "first local chat",
        time::now_ms(),
    );
    assert_eq!(collect(&config, Some(cursor)).0, ["first local chat"]);
}
