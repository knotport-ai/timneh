//! Runs the adapter over a copy of the synthetic fixtures.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use timneh_adapter_kit::{Value, json, serde_json};

const S1: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const S2: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const S3: &str = "aaaaaaaa-0000-4000-8000-000000000003";

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            let dest = to.join(e.file_name());
            fs::copy(&p, &dest).unwrap();
            // A fresh copy: files count as written now, whatever the
            // fixture's own time.
            fs::File::options()
                .write(true)
                .open(&dest)
                .unwrap()
                .set_modified(SystemTime::now())
                .unwrap();
        }
    }
}

fn fixtures(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("claude-{name}"));
    let _ = fs::remove_dir_all(&dir);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude"),
        &dir,
    );
    dir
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
    fn cursor(&self) -> String {
        self.lines
            .iter()
            .rev()
            .find_map(|l| l["cursor"].as_str())
            .unwrap()
            .to_string()
    }
}

fn collect(config: Value, cursor: Option<&str>, limit: Option<u64>) -> Run {
    run_with(json!({"config": config, "cursor": cursor, "limit": limit, "follow": false}))
}

/// A fresh run that starts at `since`.
fn collect_since(config: Value, since: &str, limit: Option<u64>) -> Run {
    run_with(
        json!({"config": config, "cursor": null, "limit": limit, "follow": false, "since": since}),
    )
}

/// Every record's thread has a thread line with `started_by` earlier in
/// the same run, as a node that never saw the thread needs.
fn assert_threads_first(run: &Run) {
    let mut seen = std::collections::HashSet::new();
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

/// The keys of every step of `limit` records, from `first` (a fresh run's
/// input) on; each step is checked with [`assert_threads_first`].
fn steps_from(first: Value, limit: u64) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    let mut input = first;
    input["limit"] = json!(limit);
    for _ in 0..1000 {
        let run = run_with(input.clone());
        assert!(run.records().len() as u64 <= limit);
        assert_threads_first(&run);
        keys.extend(run.keys());
        if run.lines.last().unwrap()["more"] == false {
            break;
        }
        input = json!({"config": input["config"], "cursor": run.cursor(), "limit": limit, "follow": false});
    }
    keys
}

fn run_with(input: Value) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-claude-code-sessions"))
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

fn main_file(dir: &Path, project: &str, session: &str) -> PathBuf {
    dir.join("projects")
        .join(project)
        .join(format!("{session}.jsonl"))
}

fn append(path: &Path, line: Value) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(f, "{line}").unwrap();
}

#[test]
fn only_what_was_said() {
    let dir = fixtures("said");
    let run = collect(json!({"folder": dir}), None, None);
    let texts: String = run
        .records()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for leaked in [
        "ide_selection",
        "Invented thinking",
        "Invented harness",
        "invented output",
        "invented file contents",
        "invented error",
        "API Error",
        "invented report",
        "invented selection",
        "lower-ranked",
    ] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
    }
    let k01 = run.record("k01").unwrap();
    assert_eq!(
        (k01["role"].as_str(), k01["text"].as_str()),
        (Some("person"), Some("Add a health check endpoint."))
    );
    assert_eq!(run.record("k12").unwrap()["role"], "system");
    assert_eq!(run.record("k15").unwrap()["role"], "peer");
    assert_eq!(
        run.record("k07").unwrap()["data"],
        json!({"tool": "Bash", "outcome": "error", "duration_ms": 1000})
    );
    assert_eq!(
        run.record("sa1").unwrap()["role"],
        "peer",
        "a subagent's first turn comes from its parent"
    );
    // The tool call still waiting has not been written.
    assert!(run.record("k19").is_none());
    assert!(run.stderr.is_empty());
}

#[test]
fn threads_titles_and_copies() {
    let dir = fixtures("threads");
    let run = collect(json!({"folder": dir}), None, None);
    let titles: Vec<&str> = run
        .threads()
        .iter()
        .filter(|t| t["key"] == S1)
        .filter_map(|t| t["title"].as_str())
        .collect();
    assert_eq!(
        titles.last(),
        Some(&"Health endpoint work"),
        "the person's own name wins"
    );
    // Lines that S2 copied from S1 are emitted once, from S1's own file.
    assert_eq!(
        run.records().iter().filter(|r| r["key"] == "k04").count(),
        1
    );
    let original = run.record("k04").unwrap().clone();
    // Once S1's file is gone, S2's copy still says it, under S1's thread.
    let gone = fixtures("threads-gone");
    fs::remove_file(main_file(&gone, "-work-beta", S1)).unwrap();
    let rest = collect(json!({"folder": gone}), None, None);
    let copy = rest.record("k04").unwrap();
    assert_eq!(
        (&copy["thread"], &copy["seq"]),
        (&original["thread"], &original["seq"])
    );
    let s1 = rest
        .threads()
        .into_iter()
        .find(|t| t["key"] == S1)
        .unwrap()
        .clone();
    assert!(
        s1.get("title").is_none(),
        "a copy does not guess the session's name"
    );
    let s2 = run
        .threads()
        .into_iter()
        .find(|t| t["key"] == S2)
        .unwrap()
        .clone();
    assert_eq!(s2["started_by"], "person");
    let s3 = run
        .threads()
        .into_iter()
        .find(|t| t["key"] == S3)
        .unwrap()
        .clone();
    assert_eq!(s3["started_by"], "agent");
    let sub = run
        .threads()
        .into_iter()
        .find(|t| t["key"] == format!("{S1}/a1"))
        .unwrap()
        .clone();
    assert_eq!(
        (sub["parent"].as_str(), sub["title"].as_str()),
        (Some(S1), Some("Endpoint check"))
    );
    let w2 = run
        .threads()
        .into_iter()
        .find(|t| t["key"] == format!("{S1}/w2"))
        .unwrap()
        .clone();
    assert_eq!(w2["title"], "Workflow step w2");
    let without = collect(
        json!({"folder": dir, "include_children": false}),
        None,
        None,
    );
    assert!(
        without
            .threads()
            .iter()
            .all(|t| !t["key"].as_str().unwrap().contains('/'))
    );
    let away = collect(
        json!({"folder": dir, "exclude_places": ["/work/epsilon/"]}),
        None,
        None,
    );
    assert!(away.threads().iter().all(|t| t["key"] != S3));
}

#[test]
fn pending_calls_partial_lines_and_shrink() {
    let dir = fixtures("growth");
    let first = collect(json!({"folder": dir}), None, None);
    let path = main_file(&dir, "-work-beta", S1);
    // Finish the half-written line and give the waiting call its result.
    let mut text = fs::read_to_string(&path).unwrap();
    text.truncate(text.rfind('\n').unwrap() + 1);
    fs::write(&path, &text).unwrap();
    append(
        &path,
        json!({"type": "user", "uuid": "k20", "parentUuid": "k19", "sessionId": S1, "cwd": "/work/beta",
        "timestamp": "2026-01-03T09:00:00.000Z",
        "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_4", "content": "invented"}]}}),
    );
    append(
        &path,
        json!({"type": "custom-title", "sessionId": S1, "customTitle": "Renamed later"}),
    );
    let second = collect(json!({"folder": dir}), Some(&first.cursor()), None);
    let k19 = second
        .record("k19")
        .expect("the call is written once its result is read");
    assert_eq!(k19["data"]["outcome"], "ok");
    // Resumed mid-file: the thread line comes again, before its first
    // record, with the title the thread has now.
    let line_of = |pred: &dyn Fn(&Value) -> bool| second.lines.iter().position(pred).unwrap();
    let thread_at = line_of(&|l| l["thread"]["key"] == S1);
    let k19_at = line_of(&|l| l["record"]["key"] == "k19");
    assert!(thread_at < k19_at);
    assert_eq!(second.lines[thread_at]["thread"]["started_by"], "person");
    assert_eq!(
        second.lines[thread_at]["thread"]["title"],
        first
            .threads()
            .into_iter()
            .rfind(|t| t["key"] == S1)
            .unwrap()["title"]
    );
    let renamed = second
        .threads()
        .into_iter()
        .rfind(|t| t["key"] == S1)
        .unwrap()
        .clone();
    assert_eq!(
        (renamed["title"].as_str(), renamed["place"].as_str()),
        (Some("Renamed later"), Some("/work/beta"))
    );
    assert!(
        second
            .records()
            .iter()
            .any(|r| r["kind"] == "event" && r["text"] == "Renamed later")
    );
    // The file shrinks: read again from the start, with the same keys.
    let shorter: String = text.lines().take(5).map(|l| format!("{l}\n")).collect();
    fs::write(&path, shorter).unwrap();
    let third = collect(json!({"folder": dir}), Some(&second.cursor()), None);
    assert!(third.keys().contains(&"k01".to_string()));
}

#[test]
fn steps_and_cold_files() {
    let dir = fixtures("cold");
    let copied_at = Instant::now();
    let all = collect(json!({"folder": dir}), None, None);
    let mut keys = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..60 {
        let run = collect(json!({"folder": dir}), cursor.as_deref(), Some(2));
        assert!(run.records().len() <= 2);
        keys.extend(run.keys());
        cursor = Some(run.cursor());
        if run.lines.last().unwrap()["more"] == false {
            break;
        }
    }
    let mut a = all.keys();
    a.sort();
    a.dedup();
    keys.sort();
    keys.dedup();
    assert_eq!(keys, a);
    // Cold files are summarised; the call that never got a result is
    // written without an outcome.
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                fs::File::options()
                    .write(true)
                    .open(e.path())
                    .unwrap()
                    .set_modified(old)
                    .unwrap();
            }
        }
    }
    // Backdating mtime may leave the creation time unchanged. The cursor
    // only summarizes files created before its two-second safety margin.
    std::thread::sleep(Duration::from_millis(2500).saturating_sub(copied_at.elapsed()));
    let run = collect(json!({"folder": dir}), None, None);
    assert_eq!(run.record("k19").unwrap()["data"]["outcome"], "no_result");
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    // One folder: the cursor holds one folder's file cursor.
    let folders = c["f"].as_object().unwrap();
    assert_eq!(folders.len(), 1);
    let fc = folders.values().next().unwrap();
    assert_eq!(
        fc["a"].as_object().unwrap().len(),
        0,
        "no offsets for cold files"
    );
    assert!(
        c.to_string().len() < 300,
        "cold files need no room in the cursor"
    );
    let again = collect(json!({"folder": dir}), Some(&run.cursor()), None);
    assert!(again.records().is_empty());
}

#[test]
fn follow_a_new_session() {
    use std::io::BufRead;
    let dir = fixtures("follow");
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-claude-code-sessions"))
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
                std::time::Instant::now(),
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
    let s4 = "aaaaaaaa-0000-4000-8000-000000000004";
    let project = dir.join("projects/-work-zeta");
    let t0 = std::time::Instant::now();
    fs::create_dir_all(&project).unwrap();
    let line = json!({"type": "user", "uuid": "z01", "parentUuid": null, "sessionId": s4, "cwd": "/work/zeta",
        "timestamp": "2026-01-04T08:00:00.000Z", "origin": {"kind": "human"}, "message": {"content": "A new session."}});
    fs::write(project.join(format!("{s4}.jsonl")), format!("{line}\n")).unwrap();
    let mut seen = false;
    let mut delay = None;
    while let Ok((at, v)) = rx.recv_timeout(Duration::from_secs(5)) {
        if v["record"]["key"] == "z01" {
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

/// Collects from no cursor in steps of `limit` records until the source
/// says it has no more; returns the keys and threads emitted.
fn stepped(
    config: &Value,
    limit: u64,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
    usize,
) {
    let mut keys = std::collections::BTreeSet::new();
    let mut threads = std::collections::BTreeSet::new();
    let mut cursor: Option<String> = None;
    let mut calls = 0;
    loop {
        let run = collect(config.clone(), cursor.as_deref(), Some(limit));
        calls += 1;
        assert!(run.records().len() as u64 <= limit);
        keys.extend(run.keys());
        threads.extend(
            run.threads()
                .iter()
                .map(|t| t["key"].as_str().unwrap().to_string()),
        );
        cursor = Some(run.cursor());
        if run.lines.last().unwrap()["more"] == false || calls > 10_000 {
            return (keys, threads, calls);
        }
    }
}

#[test]
fn steps_over_many_sessions_lose_nothing() {
    // Three hundred old sessions: every one must be read, whatever the limit.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("claude-many");
    let _ = fs::remove_dir_all(&dir);
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    for i in 0..300 {
        let project = dir.join(format!("projects/-work-p{}", i % 7));
        fs::create_dir_all(&project).unwrap();
        let session = format!("bbbbbbbb-0000-4000-8000-{i:012}");
        let mut text = String::new();
        let mut parent = Value::Null;
        for j in 0..1 + i % 9 {
            let (u, a) = (format!("s{i}-u{j}"), format!("s{i}-a{j}"));
            text.push_str(&format!("{}\n", json!({"type": "user", "uuid": u, "parentUuid": parent, "sessionId": session,
                "cwd": "/work/many", "timestamp": "2026-01-01T00:00:00.000Z", "origin": {"kind": "human"},
                "message": {"content": format!("Invented prompt {j}.")}})));
            text.push_str(&format!("{}\n", json!({"type": "assistant", "uuid": a, "parentUuid": u, "sessionId": session,
                "cwd": "/work/many", "timestamp": "2026-01-01T00:00:01.000Z",
                "message": {"content": [{"type": "text", "text": format!("Invented answer {j}.")}]}})));
            parent = json!(a);
        }
        let path = project.join(format!("{session}.jsonl"));
        fs::write(&path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    std::thread::sleep(Duration::from_millis(2500));
    let config = json!({"folder": dir});
    let all = collect(config.clone(), None, None);
    let all_keys: std::collections::BTreeSet<String> = all.keys().into_iter().collect();
    assert_eq!(all.threads().len(), 300);
    for limit in [500, 100] {
        let (keys, threads, calls) = stepped(&config, limit);
        assert_eq!(
            keys, all_keys,
            "limit {limit}: every record, in {calls} calls"
        );
        assert_eq!(threads.len(), 300, "limit {limit}: every session");
    }
}

fn assistant_line(at: &str, uuid: &str) -> Value {
    json!({"type": "assistant", "uuid": uuid, "parentUuid": "n02", "sessionId": S3, "timestamp": at,
        "cwd": "/work/epsilon", "message": {"content": [{"type": "text", "text": "Invented later words."}]}})
}

#[test]
fn every_run_writes_the_threads_it_continues() {
    let dir = fixtures("again");
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None, None);
    assert_threads_first(&first);
    let path = main_file(&dir, "-work-epsilon", S3);
    append(&path, assistant_line("2026-01-03T09:00:00.000Z", "z1"));
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert_eq!(second.keys(), vec!["z1".to_string()]);
    assert_threads_first(&second);
    // The same thread line as before: every field kept.
    let before = first
        .threads()
        .into_iter()
        .rfind(|t| t["key"] == S3)
        .unwrap()
        .clone();
    assert_eq!(second.threads()[0].clone(), before);
    // Steps of one record: each writes the thread lines of its records.
    let all: std::collections::BTreeSet<String> = collect(config.clone(), None, None)
        .keys()
        .into_iter()
        .collect();
    let input = json!({"config": config, "cursor": null, "follow": false});
    assert_eq!(steps_from(input, 1), all);
}

#[test]
fn since_leaves_out_what_came_before() {
    let dir = fixtures("since");
    let config = json!({"folder": dir});
    let all = collect(config.clone(), None, None);
    let none = collect_since(config.clone(), "2026-02-01T00:00:00Z", None);
    assert!(none.records().is_empty());
    assert!(none.threads().is_empty());
    let since = "2026-01-03T08:00:10.000Z";
    let mid = collect_since(config.clone(), since, None);
    assert_threads_first(&mid);
    let newer: Vec<String> = all
        .records()
        .iter()
        .filter(|r| r["occurred_at"].as_str().is_some_and(|t| t >= since))
        .map(|r| r["key"].as_str().unwrap().to_string())
        .collect();
    for k in &newer {
        assert!(mid.keys().contains(k), "{k} is newer");
    }
    for r in mid.records() {
        if let Some(t) = r["occurred_at"].as_str() {
            assert!(t >= since, "{} is older", r["key"]);
        }
    }
    // Only threads with newer records are written.
    let threads: std::collections::BTreeSet<&str> = mid
        .threads()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(threads, [S1, S2].into_iter().collect());
    // A title given before `since` comes with the thread line, which
    // describes the thread as its first lines do.
    let s1 = mid.threads().into_iter().find(|t| t["key"] == S1).unwrap();
    assert_eq!(s1["title"], "Health endpoint work");
    assert_eq!(s1["started_at"], "2026-01-03T08:00:00.000Z");
    // In steps, the time stays in the cursor: the same keys.
    let input = json!({"config": config, "cursor": null, "follow": false, "since": since});
    assert_eq!(steps_from(input, 1), mid.keys().into_iter().collect());
    // Later runs leave out an old line and write a newer one after its
    // thread's line, which says who began the thread.
    let path = main_file(&dir, "-work-epsilon", S3);
    append(&path, assistant_line("2026-01-03T08:00:05.000Z", "old"));
    let later = collect(config.clone(), Some(&mid.cursor()), None);
    assert!(later.records().is_empty());
    append(&path, assistant_line("2026-01-03T09:00:00.000Z", "new"));
    let newest = collect(config.clone(), Some(&later.cursor()), None);
    assert_eq!(newest.keys(), vec!["new".to_string()]);
    assert_threads_first(&newest);
    let s3 = all.threads().into_iter().find(|t| t["key"] == S3).unwrap();
    assert_eq!(newest.threads()[0]["started_by"], s3["started_by"]);
    assert_eq!(newest.threads()[0]["started_at"], s3["started_at"]);
}

#[test]
fn a_file_changed_before_since_counts_as_read() {
    let dir = fixtures("since-file");
    let config = json!({"folder": dir});
    let path = main_file(&dir, "-work-epsilon", S3);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(5 * 86_400))
        .unwrap();
    let since = timneh_adapter_kit::time::rfc3339_ms(
        timneh_adapter_kit::time::now_ms() - 2 * 86_400 * 1000,
    );
    let run = collect_since(config.clone(), &since, None);
    assert!(run.records().is_empty());
    assert!(run.threads().iter().all(|t| t["key"] != S3));
}
