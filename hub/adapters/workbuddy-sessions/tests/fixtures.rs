//! Runs the adapter over a copy of the synthetic fixtures.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use timneh_adapter_kit::{Value, json, serde_json};

const S1: &str = "11111111-0000-4000-8000-000000000001";
const S2: &str = "11111111-0000-4000-8000-000000000002";
const S3: &str = "11111111-0000-4000-8000-000000000003";
const BIN: &str = env!("CARGO_BIN_EXE_timneh-adapter-workbuddy-sessions");

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    // Sessions are read oldest created first, so copy in a fixed order:
    // directory order differs between systems.
    let mut entries: Vec<_> = fs::read_dir(from).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            let dest = to.join(e.file_name());
            fs::copy(&p, &dest).unwrap();
            // A fresh copy: files count as written now.
            set_time(&dest, SystemTime::now());
        }
    }
}

fn set_time(path: &Path, t: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn fixtures(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("workbuddy-{name}"));
    let _ = fs::remove_dir_all(&dir);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/workbuddy"),
        &dir,
    );
    dir
}

fn session_file(dir: &Path, project: &str, session: &str) -> PathBuf {
    dir.join("projects")
        .join(project)
        .join(format!("{session}.jsonl"))
}

fn append(path: &Path, line: Value) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(f, "{line}").unwrap();
}

fn key(session: &str, id: &str) -> String {
    format!("{session}:{id}")
}

struct Run {
    lines: Vec<Value>,
    stderr: String,
}

impl Run {
    fn records(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("record")).collect()
    }
    fn threads(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("thread")).collect()
    }
    fn keys(&self) -> Vec<String> {
        self.records()
            .iter()
            .map(|r| r["key"].as_str().unwrap().to_string())
            .collect()
    }
    fn record(&self, key: &str) -> Option<&Value> {
        self.records().into_iter().find(|r| r["key"] == key)
    }
    fn last_thread(&self, key: &str) -> Value {
        self.threads()
            .into_iter()
            .rfind(|t| t["key"] == key)
            .unwrap()
            .clone()
    }
    fn cursor(&self) -> String {
        self.lines
            .iter()
            .rev()
            .find_map(|l| l["cursor"].as_str())
            .unwrap()
            .to_string()
    }
    fn more(&self) -> bool {
        self.lines.last().unwrap()["more"] == true
    }
}

fn run_with(input: Value) -> Run {
    let mut child = Command::new(BIN)
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{input}").unwrap();
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(child.wait().unwrap().success(), "collect failed: {out}");
    drop(stdin);
    let lines = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    Run { lines, stderr }
}

fn collect(config: Value, cursor: Option<&str>, limit: Option<u64>) -> Run {
    run_with(json!({"config": config, "cursor": cursor, "limit": limit, "follow": false}))
}

fn collect_since(config: Value, since: &str) -> Run {
    run_with(json!({"config": config, "cursor": null, "follow": false, "since": since}))
}

/// Every record's thread has a thread line with `started_by` earlier in
/// the same run, as a node that never saw the thread needs.
fn assert_threads_first(run: &Run) {
    let mut seen = HashSet::new();
    for l in &run.lines {
        if let Some(t) = l.get("thread")
            && t["started_by"].is_string()
        {
            seen.insert(t["key"].as_str().unwrap().to_string());
        }
        if let Some(t) = l.get("record").and_then(|r| r["thread"].as_str()) {
            assert!(
                seen.contains(t),
                "record {} before its thread line",
                l["record"]["key"]
            );
        }
    }
}

#[test]
fn only_what_was_said() {
    let dir = fixtures("said");
    let run = collect(json!({"folder": dir}), None, None);
    assert_threads_first(&run);
    let texts: String = run
        .records()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for leaked in [
        "must never be emitted",
        "Invented",
        "current_time",
        "router.rs",
    ] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
    }
    let m01 = run.record(&key(S1, "m01")).unwrap();
    assert_eq!(
        (m01["role"].as_str(), m01["text"].as_str()),
        (Some("person"), Some("Add a health check endpoint."))
    );
    assert_eq!(m01["occurred_at"], "2026-01-05T09:00:01.000Z");
    let m08 = run.record(&key(S1, "m08")).unwrap();
    assert_eq!(
        m08["text"],
        "\u{8bf7}\u{628a}\u{7aef}\u{53e3}\u{6539}\u{6210} 8080\u{3002}"
    );
    assert_eq!(run.record(&key(S1, "m09")).unwrap()["role"], "agent");
    assert_eq!(
        run.record(&key(S1, "m03")).unwrap()["data"],
        json!({"tool": "Read", "outcome": "ok", "duration_ms": 500})
    );
    assert_eq!(
        run.record(&key(S1, "m05")).unwrap()["data"],
        json!({"tool": "Bash", "outcome": "error", "duration_ms": 1000})
    );
    // A call still waiting, and the line still being written: not yet.
    assert!(run.record(&key(S1, "m10")).is_none());
    assert!(run.record(&key(S1, "m11")).is_none());
    // Internal prompts, failed replies, harness text, a reply still being
    // written and a scheduled prompt are left out.
    for id in ["n01", "n03", "n05", "n06"] {
        assert!(run.record(&key(S2, id)).is_none(), "{id}");
    }
    assert!(run.record(&key(S3, "o01")).is_none());
    assert_eq!(
        run.keys().len(),
        11,
        "eight messages, two activities, a title"
    );
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

#[test]
fn threads_and_titles() {
    let dir = fixtures("threads");
    let run = collect(json!({"folder": dir}), None, None);
    let s1 = run.last_thread(S1);
    assert_eq!(s1["title"], "Health check endpoint");
    assert_eq!(
        (s1["place"].as_str(), s1["client"].as_str()),
        (Some("/work/alpha"), Some("workbuddy"))
    );
    assert_eq!(
        (s1["started_by"].as_str(), s1["started_at"].as_str()),
        (Some("person"), Some("2026-01-05T09:00:00.000Z"))
    );
    // The first thread line came before the title, named by the first words.
    assert_eq!(run.threads()[0]["title"], "Add a health check endpoint.");
    let title = run
        .records()
        .into_iter()
        .find(|r| r["kind"] == "event")
        .unwrap()
        .clone();
    assert_eq!(
        (title["text"].as_str(), title["data"]["title"].as_str()),
        (Some("Health check endpoint"), Some("generated"))
    );
    assert_eq!(run.last_thread(S2)["title"], "Summarise the release notes.");
    let s3 = run.last_thread(S3);
    assert_eq!(
        (s3["started_by"].as_str(), s3.get("title")),
        (Some("system"), None)
    );
    let away = collect(
        json!({"folder": dir, "exclude_places": ["/work/beta/"]}),
        None,
        None,
    );
    assert!(away.threads().iter().all(|t| t["key"] != S3));
    assert!(away.records().iter().all(|r| r["thread"] != S3));
}

#[test]
fn a_second_run_emits_nothing_new() {
    let dir = fixtures("again");
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None, None);
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert!(second.records().is_empty());
    assert!(second.threads().is_empty());
    assert!(!second.more());
}

#[test]
fn a_growing_file_emits_only_new_lines() {
    let dir = fixtures("growth");
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None, None);
    let path = session_file(&dir, "work-alpha", S1);
    // Finish the half-written line, answer the waiting call, rename the
    // session and say one more thing.
    let mut text = fs::read_to_string(&path).unwrap();
    text.truncate(text.rfind('\n').unwrap() + 1);
    fs::write(&path, &text).unwrap();
    let line = |v: Value| {
        let mut v = v;
        v["sessionId"] = json!(S1);
        v["cwd"] = json!("/work/alpha");
        v
    };
    append(
        &path,
        line(
            json!({"type": "message", "id": "m11", "role": "assistant", "status": "completed",
            "timestamp": 1_767_603_611_000_i64, "content": [{"type": "output_text", "text": "Editing the port now."}]}),
        ),
    );
    append(
        &path,
        line(
            json!({"type": "function_call_result", "id": "m12", "callId": "call_edit_1", "name": "Edit",
            "status": "completed", "timestamp": 1_767_603_612_000_i64, "output": {"type": "text", "text": "invented"}}),
        ),
    );
    append(
        &path,
        line(
            json!({"type": "ai-title", "id": "t02", "aiTitle": "Renamed later", "timestamp": 1_767_603_613_000_i64}),
        ),
    );
    append(
        &path,
        line(
            json!({"type": "message", "id": "m13", "role": "assistant", "status": "completed",
            "timestamp": 1_767_603_614_000_i64, "content": [{"type": "output_text", "text": "All set."}]}),
        ),
    );
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert_threads_first(&second);
    let mut keys = second.keys();
    keys.sort();
    let title_key = second
        .records()
        .into_iter()
        .find(|r| r["kind"] == "event")
        .unwrap()["key"]
        .as_str()
        .unwrap()
        .to_string();
    let mut want = vec![key(S1, "m10"), key(S1, "m11"), key(S1, "m13"), title_key];
    want.sort();
    assert_eq!(keys, want, "only the new lines");
    assert_eq!(
        second.record(&key(S1, "m10")).unwrap()["data"]["outcome"],
        "ok"
    );
    // Resumed mid-file: the thread line comes again first, as before.
    assert_eq!(second.threads()[0], &first.last_thread(S1));
    let renamed = second.last_thread(S1);
    assert_eq!(
        (renamed["title"].as_str(), renamed["place"].as_str()),
        (Some("Renamed later"), Some("/work/alpha"))
    );
    // Nothing more after that.
    let third = collect(config.clone(), Some(&second.cursor()), None);
    assert!(third.records().is_empty());
    // The file shrinks: read again from the start, with the same keys.
    let shorter: String = text.lines().take(4).map(|l| format!("{l}\n")).collect();
    fs::write(&path, shorter).unwrap();
    let fourth = collect(config.clone(), Some(&third.cursor()), None);
    assert!(fourth.keys().contains(&key(S1, "m01")));
}

#[test]
fn a_reply_written_in_place_is_read_when_done() {
    const PARTIAL: &str = "Invented partial reply that must never be emitted.";
    let finish = |text: &str, reply: &str| {
        text.replace("\"status\":\"streaming\"", "\"status\":\"completed\"")
            .replace(PARTIAL, reply)
    };
    // Finished in place with the same length, after later lines: only the
    // finished reply is read again.
    let dir = fixtures("in-place");
    let config = json!({"folder": dir});
    let path = session_file(&dir, "work-alpha", S2);
    append(
        &path,
        json!({"type": "message", "id": "n07", "role": "user", "sessionId": S2, "cwd": "/work/alpha",
            "timestamp": 1_767_607_207_000_i64, "content": [{"type": "input_text", "text": "Later words."}]}),
    );
    let first = collect(config.clone(), None, None);
    assert!(first.record(&key(S2, "n06")).is_none());
    assert!(first.record(&key(S2, "n07")).is_some());
    let text = fs::read_to_string(&path).unwrap();
    let padded = format!("{:<width$}", "Final reply.", width = PARTIAL.len());
    fs::write(&path, finish(&text, &padded)).unwrap();
    set_time(&path, SystemTime::now() + Duration::from_secs(1));
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert_threads_first(&second);
    assert_eq!(second.keys(), vec![key(S2, "n06")]);
    assert_eq!(
        second.record(&key(S2, "n06")).unwrap()["text"],
        "Final reply."
    );
    let third = collect(config, Some(&second.cursor()), None);
    assert!(third.records().is_empty());
    // Finished with another length: the file is read again from the start,
    // with the same keys.
    let dir = fixtures("in-place-longer");
    let config = json!({"folder": dir});
    let path = session_file(&dir, "work-alpha", S2);
    let first = collect(config.clone(), None, None);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, finish(&text, "Final reply, longer than it was.")).unwrap();
    let second = collect(config, Some(&first.cursor()), None);
    assert_threads_first(&second);
    let mut keys = second.keys();
    keys.sort();
    assert_eq!(keys, [key(S2, "n02"), key(S2, "n04"), key(S2, "n06")]);
    assert_eq!(
        second.record(&key(S2, "n06")).unwrap()["text"],
        "Final reply, longer than it was."
    );
}

#[test]
fn steps_lose_nothing() {
    let dir = fixtures("steps");
    let config = json!({"folder": dir});
    let all: BTreeSet<String> = collect(config.clone(), None, None)
        .keys()
        .into_iter()
        .collect();
    for limit in [1, 2, 5] {
        let mut keys = BTreeSet::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let run = collect(config.clone(), cursor.as_deref(), Some(limit));
            assert!(run.records().len() as u64 <= limit);
            assert_threads_first(&run);
            keys.extend(run.keys());
            cursor = Some(run.cursor());
            if !run.more() {
                break;
            }
        }
        assert_eq!(keys, all, "limit {limit}");
    }
}

#[test]
fn cold_files_settle_and_waiting_calls_end() {
    let dir = fixtures("cold");
    let copied_at = Instant::now();
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                set_time(&e.path(), old);
            }
        }
    }
    // The cursor only summarises files created before its safety margin.
    std::thread::sleep(Duration::from_millis(2500).saturating_sub(copied_at.elapsed()));
    let run = collect(json!({"folder": dir}), None, None);
    for (session, id) in [(S1, "m10"), (S3, "o03")] {
        assert_eq!(
            run.record(&key(session, id)).unwrap()["data"]["outcome"],
            "no_result"
        );
    }
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    let fc = c["f"].as_object().unwrap().values().next().unwrap().clone();
    assert_eq!(
        fc["a"].as_object().unwrap().len(),
        0,
        "no offsets for cold files"
    );
    let again = collect(json!({"folder": dir}), Some(&run.cursor()), None);
    assert!(again.records().is_empty());
}

#[test]
fn since_leaves_out_what_came_before() {
    let dir = fixtures("since");
    let config = json!({"folder": dir});
    let all = collect(config.clone(), None, None);
    let none = collect_since(config.clone(), "2026-02-01T00:00:00Z");
    assert!(none.records().is_empty());
    assert!(none.threads().is_empty());
    let since = "2026-01-05T09:00:07.000Z";
    let mid = collect_since(config.clone(), since);
    assert_threads_first(&mid);
    let newer: BTreeSet<String> = all
        .records()
        .iter()
        .filter(|r| r["occurred_at"].as_str().is_some_and(|t| t >= since))
        .map(|r| r["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(mid.keys().into_iter().collect::<BTreeSet<_>>(), newer);
    // The title given before `since` comes with the thread line.
    let s1 = mid.last_thread(S1);
    assert_eq!(s1["title"], "Health check endpoint");
    assert_eq!(s1["started_at"], "2026-01-05T09:00:00.000Z");
    // Later runs keep the start time: an older line stays out.
    let path = session_file(&dir, "work-beta", S3);
    let old = json!({"type": "message", "id": "o04", "role": "assistant", "status": "completed", "sessionId": S3,
        "cwd": "/work/beta", "timestamp": 1_767_603_605_000_i64, "content": [{"type": "output_text", "text": "Older."}]});
    append(&path, old);
    let later = collect(config, Some(&mid.cursor()), None);
    assert!(later.records().is_empty());
}

#[test]
fn follow_a_new_session() {
    let dir = fixtures("follow");
    let mut child = Command::new(BIN)
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"config": {"folder": dir}, "cursor": null, "follow": true})
    )
    .unwrap();
    let out = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send((
                Instant::now(),
                serde_json::from_str::<Value>(&line).unwrap(),
            ));
        }
    });
    loop {
        let (_, line) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("initial cursor");
        if line.get("cursor").is_some() {
            break;
        }
    }
    while rx.recv_timeout(Duration::from_millis(500)).is_ok() {}
    // A new session in a project folder that did not exist.
    let s4 = "11111111-0000-4000-8000-000000000004";
    let project = dir.join("projects/work-gamma");
    let t0 = Instant::now();
    fs::create_dir_all(&project).unwrap();
    let line = json!({"type": "message", "id": "z01", "role": "user", "sessionId": s4, "cwd": "/work/gamma",
        "timestamp": 1_767_700_000_000_i64, "content": [{"type": "input_text", "text": "A new session."}]});
    fs::write(project.join(format!("{s4}.jsonl")), format!("{line}\n")).unwrap();
    let mut seen = false;
    let mut delay = None;
    while let Ok((at, v)) = rx.recv_timeout(Duration::from_secs(5)) {
        if v["record"]["key"] == key(s4, "z01") {
            seen = true;
        } else if seen && v.get("cursor").is_some() {
            delay = Some(at - t0);
            break;
        }
    }
    drop(stdin);
    let _ = child.wait();
    let d = delay.expect("the new session is emitted");
    assert!(d <= Duration::from_secs(2), "took {d:?}");
}
