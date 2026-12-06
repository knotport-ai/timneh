//! Runs the adapter over a copy of the synthetic fixtures.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use timneh_adapter_kit::{Value, hash, json, serde_json};

const A: &str = "00000001-0000-7000-8000-000000000001";
const B: &str = "00000002-0000-7000-8000-000000000002";
const G: &str = "00000003-0000-7000-8000-000000000003";
const C: &str = "00000005-0000-7000-8000-000000000005";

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
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("codex-{name}"));
    let _ = fs::remove_dir_all(&dir);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/codex"),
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
    fn cursor(&self) -> String {
        self.lines
            .iter()
            .rev()
            .find_map(|l| l["cursor"].as_str())
            .unwrap()
            .to_string()
    }
    fn texts(&self) -> String {
        self.records()
            .iter()
            .filter_map(|r| r["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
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
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-codex-sessions"))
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

fn rollout(dir: &Path, id: &str) -> PathBuf {
    let day = dir.join("sessions/2026/01/02");
    fs::read_dir(day)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().contains(id))
        .unwrap()
}

#[test]
fn only_what_was_said() {
    let dir = fixtures("said");
    let run = collect(json!({"folder": dir}), None, None);
    let texts = run.texts();
    for leaked in [
        "Context from my IDE",
        "<stdin>",
        "piped",
        "base instructions",
        "Invented reasoning",
        "invented secret",
        "invented output",
        "invented diff",
        "TRANSCRIPT",
        "environment_context",
        "questionItemId",
    ] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
    }
    assert!(texts.contains("Please rename the parser module."));
    assert!(texts.contains("Yes, keep the old name as an alias."));
    assert!(
        texts.contains("Summarize this log."),
        "the compressed rollout is read"
    );
    for r in run.records().iter().filter(|r| r["kind"] == "activity") {
        let d = r["data"].as_object().unwrap();
        assert!(d.keys().all(|k| {
            [
                "tool",
                "outcome",
                "server",
                "exit_code",
                "files",
                "duration_ms",
            ]
            .contains(&k.as_str())
        }));
    }
    assert!(run.stderr.is_empty());
}

#[test]
fn threads_and_copies() {
    let dir = fixtures("threads");
    let run = collect(json!({"folder": dir}), None, None);
    let keys = run.keys();
    // The child's copy of the parent's lines is not emitted again.
    assert_eq!(keys.iter().filter(|k| k.ends_with(":t1:u1")).count(), 1);
    assert!(keys.iter().all(|k| !k.starts_with(&format!("{B}:t1"))));
    let child = run
        .threads()
        .into_iter()
        .find(|t| t["key"] == B)
        .unwrap()
        .clone();
    assert_eq!(child["started_by"], "agent");
    assert_eq!(child["parent"], A);
    let peer = run
        .records()
        .into_iter()
        .find(|r| r["thread"] == B && r["role"] == "peer")
        .unwrap()
        .clone();
    assert_eq!(peer["text"], "Find every caller of the parser.");
    // Reviewer threads are left out by default, and can be asked for.
    assert!(run.threads().iter().all(|t| t["key"] != G));
    let with = collect(json!({"folder": dir, "include_system": true}), None, None);
    let g = with
        .threads()
        .into_iter()
        .find(|t| t["key"] == G)
        .unwrap()
        .clone();
    assert_eq!(g["started_by"], "system");
    // Without children, the child thread is left out.
    let without = collect(
        json!({"folder": dir, "include_children": false}),
        None,
        None,
    );
    assert!(without.threads().iter().all(|t| t["key"] != B));
    let away = collect(
        json!({"folder": dir, "exclude_places": ["/work/alpha"]}),
        None,
        None,
    );
    assert!(away.threads().iter().all(|t| t["place"] != "/work/alpha"));
    // Names: the newest name is the thread's title.
    let last_a = run
        .threads()
        .into_iter()
        .rev()
        .find(|t| t["key"] == A)
        .unwrap()
        .clone();
    assert_eq!(last_a["title"], "Parser rename and alias");
    // A name also gives an event, keyed by the name's hash, that marks the
    // title as the name; like every record of a thread, it has `seq`.
    let events: Vec<&Value> = run
        .records()
        .into_iter()
        .filter(|r| r["kind"] == "event")
        .collect();
    let h = hash::short("Parser rename and alias".as_bytes());
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|e| e["data"]["title"] == "name"));
    let a = events.iter().find(|e| e["thread"] == A).unwrap();
    assert_eq!(a["key"], format!("{A}:title:{h}"));
    assert_eq!(a["seq"], 0);
    assert!(
        events
            .iter()
            .any(|e| e["thread"] == C && e["text"] == "Log summary")
    );
    assert!(
        run.records()
            .iter()
            .all(|r| r.get("thread").is_none() || r["seq"].is_i64())
    );
    let c = run
        .threads()
        .into_iter()
        .rev()
        .find(|t| t["key"] == C)
        .unwrap()
        .clone();
    assert_eq!(c["title"], "Log summary");
    // Without a name, the title is the start of the person's first words.
    let f = run
        .threads()
        .into_iter()
        .rev()
        .find(|t| t["key"] == "00000004-0000-7000-8000-000000000004")
        .unwrap()
        .clone();
    assert_eq!(f["title"], "Try a different name instead.");
}

#[test]
fn growth_partial_line_and_shrink() {
    let dir = fixtures("growth");
    let first = collect(json!({"folder": dir}), None, None);
    let cursor = first.cursor();
    let path = rollout(&dir, A);
    // Finish the half-written line: it is read once complete.
    let mut text = fs::read_to_string(&path).unwrap();
    let cut = text.rfind('\n').unwrap() + 1;
    text.truncate(cut);
    let line = json!({"timestamp": "2026-01-02T10:59:59.000Z", "ordinal": 19, "type": "event_msg", "payload": {
        "type": "item_completed", "thread_id": A, "turn_id": "t3",
        "item": {"type": "AgentMessage", "id": "a4", "content": [{"type": "Text", "text": "One more thing."}]}}});
    text.push_str(&format!("{line}\n"));
    fs::write(&path, &text).unwrap();
    let second = collect(json!({"folder": dir}), Some(&cursor), None);
    // The offset ended before the half line, so only the new line is read.
    assert_eq!(second.keys(), vec![format!("{A}:t3:a4")]);
    // The file shrinks: it is read again from the start, with the same keys.
    let shorter: String = text.lines().take(6).map(|l| format!("{l}\n")).collect();
    fs::write(&path, shorter).unwrap();
    let third = collect(json!({"folder": dir}), Some(&second.cursor()), None);
    assert!(!third.keys().is_empty());
    assert!(third.keys().iter().all(|k| first.keys().contains(k)));
}

#[test]
fn steps_and_cold_files() {
    let dir = fixtures("cold");
    let copied_at = Instant::now();
    let all = collect(json!({"folder": dir}), None, None);
    let mut keys = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..50 {
        let run = collect(json!({"folder": dir}), cursor.as_deref(), Some(3));
        assert!(run.records().len() <= 3);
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
    // Files untouched for days are summarised: the cursor keeps no offsets.
    let old = SystemTime::now() - Duration::from_secs(10 * 86_400);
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
    // A summarised file that grows is read again.
    let path = rollout(&dir, B);
    let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    let line = json!({"timestamp": "2026-01-02T12:00:00.000Z", "ordinal": 8, "type": "event_msg", "payload": {
        "type": "item_completed", "thread_id": B, "turn_id": "tb2",
        "item": {"type": "AgentMessage", "id": "b2", "content": [{"type": "Text", "text": "Later."}]}}});
    writeln!(f, "{line}").unwrap();
    drop(f);
    let grown = collect(json!({"folder": dir}), Some(&again.cursor()), None);
    assert!(grown.keys().contains(&format!("{B}:tb2:b2")));
}

/// A following `collect`, read line by line as it runs.
struct Follower {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    rx: std::sync::mpsc::Receiver<(std::time::Instant, Value)>,
}

impl Follower {
    fn start(config: Value) -> Follower {
        let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-codex-sessions"))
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
            json!({"config": config, "cursor": null, "follow": true})
        )
        .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send((
                    std::time::Instant::now(),
                    serde_json::from_str(&line).unwrap(),
                ));
            }
        });
        let mut f = Follower {
            child,
            stdin: Some(stdin),
            rx,
        };
        loop {
            let (_, line) =
                f.rx.recv_timeout(Duration::from_secs(5))
                    .expect("initial cursor");
            if line.get("cursor").is_some() {
                break;
            }
        }
        f.quiet();
        f
    }

    /// Waits until no line came for half a second.
    fn quiet(&mut self) {
        while self.rx.recv_timeout(Duration::from_millis(500)).is_ok() {}
    }

    /// Time until the record `key` and a cursor after it arrive.
    fn until(&mut self, key: &str, from: std::time::Instant) -> Option<Duration> {
        let mut seen = false;
        while let Ok((at, v)) = self.rx.recv_timeout(Duration::from_secs(5)) {
            if v["record"]["key"] == key {
                seen = true;
            } else if seen && v.get("cursor").is_some() {
                return Some(at - from);
            }
        }
        None
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

#[test]
fn follow_new_and_resumed_rollouts() {
    let dir = fixtures("follow");
    let mut f = Follower::start(json!({"folder": dir}));
    // A new thread, in a day folder that did not exist.
    let id = "00000007-0000-7000-8000-000000000007";
    let day = dir.join("sessions/2026/01/05");
    let t0 = std::time::Instant::now();
    fs::create_dir_all(&day).unwrap();
    let lines = [
        json!({"timestamp": "2026-01-05T08:00:00.000Z", "ordinal": 0, "type": "session_meta", "payload": {
            "id": id, "timestamp": "2026-01-05T08:00:00.000Z", "cwd": "/work/eta", "originator": "codex-tui",
            "source": "cli", "thread_source": "user", "history_mode": "paginated"}}),
        json!({"timestamp": "2026-01-05T08:00:01.000Z", "ordinal": 1, "type": "event_msg", "payload": {
            "type": "item_completed", "thread_id": id, "turn_id": "tz",
            "item": {"type": "UserMessage", "id": "z1", "content": [{"type": "text", "text": "A new thread."}]}}}),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(
        day.join(format!("rollout-2026-01-05T08-00-00-{id}.jsonl")),
        text,
    )
    .unwrap();
    let d = f
        .until(&format!("{id}:tz:z1"), t0)
        .expect("the new thread is emitted");
    assert!(d <= Duration::from_secs(2), "took {d:?}");
    f.quiet();
    // A compressed rollout is made plain again on resume, then grows.
    let arch = dir.join("archived_sessions");
    let zst = fs::read_dir(&arch)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().ends_with(".zst"))
        .unwrap();
    let mut plain = zstd::decode_all(fs::File::open(&zst).unwrap()).unwrap();
    let more = json!({"timestamp": "2026-01-05T09:00:00.000Z", "ordinal": 3, "type": "event_msg", "payload": {
        "type": "item_completed", "thread_id": C, "turn_id": "tr",
        "item": {"type": "UserMessage", "id": "r1", "content": [{"type": "text", "text": "Resumed."}]}}});
    plain.extend(format!("{more}\n").as_bytes());
    let t0 = std::time::Instant::now();
    fs::write(zst.with_extension(""), &plain).unwrap();
    fs::remove_file(&zst).unwrap();
    let d = f
        .until(&format!("{C}:tr:r1"), t0)
        .expect("the resumed thread is emitted");
    assert!(d <= Duration::from_secs(2), "took {d:?}");
}

#[test]
fn steps_over_many_rollouts_lose_nothing() {
    // Three hundred old rollouts: every one must be read, whatever the limit.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("codex-many");
    let _ = fs::remove_dir_all(&dir);
    let day = dir.join("sessions/2026/01/01");
    fs::create_dir_all(&day).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    for i in 0..300 {
        let id = format!("00000000-0000-7000-8000-{i:012}");
        let mut text = format!(
            "{}\n",
            json!({"timestamp": "2026-01-01T00:00:00.000Z", "ordinal": 0, "type": "session_meta",
            "payload": {"id": id, "cwd": "/work/many", "originator": "codex-tui", "source": "cli",
                "thread_source": "user", "history_mode": "paginated"}})
        );
        for j in 0..1 + i % 9 {
            for (n, ty, item) in [
                (
                    2 * j + 1,
                    "UserMessage",
                    json!({"type": "UserMessage", "id": format!("u{j}"), "content": [{"type": "text", "text": format!("Invented prompt {j}.")}]}),
                ),
                (
                    2 * j + 2,
                    "AgentMessage",
                    json!({"type": "AgentMessage", "id": format!("a{j}"), "content": [{"type": "Text", "text": format!("Invented answer {j}.")}]}),
                ),
            ] {
                let _ = ty;
                text.push_str(&format!("{}\n", json!({"timestamp": "2026-01-01T00:00:01.000Z", "ordinal": n, "type": "event_msg",
                    "payload": {"type": "item_completed", "thread_id": id, "turn_id": "t", "item": item}})));
            }
        }
        let path = day.join(format!("rollout-2026-01-01T00-00-00-{id}.jsonl"));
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
    let all: std::collections::BTreeSet<String> = collect(config.clone(), None, None)
        .keys()
        .into_iter()
        .collect();
    for limit in [500, 100] {
        let mut keys = std::collections::BTreeSet::new();
        let mut cursor: Option<String> = None;
        for _ in 0..10_000 {
            let run = collect(config.clone(), cursor.as_deref(), Some(limit));
            assert!(run.records().len() as u64 <= limit);
            keys.extend(run.keys());
            cursor = Some(run.cursor());
            if run.lines.last().unwrap()["more"] == false {
                break;
            }
        }
        assert_eq!(keys, all, "limit {limit}: every record");
    }
}

const L: &str = "00000006-0000-7000-8000-000000000006";

/// The rollout of thread `id`, wherever it is under `sessions/`.
fn find_rollout(dir: &Path, id: &str) -> PathBuf {
    fn walk(d: &Path, id: &str) -> Option<PathBuf> {
        for e in fs::read_dir(d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(f) = walk(&p, id) {
                    return Some(f);
                }
            } else if p.to_string_lossy().contains(id) {
                return Some(p);
            }
        }
        None
    }
    walk(&dir.join("sessions"), id).unwrap()
}

fn agent_line(id: &str, ordinal: i64, at: &str, item: &str) -> String {
    let line = json!({"timestamp": at, "ordinal": ordinal, "type": "event_msg", "payload": {
        "type": "item_completed", "thread_id": id, "turn_id": "tz",
        "item": {"type": "AgentMessage", "id": item, "content": [{"type": "Text", "text": "Invented later words."}]}}});
    format!("{line}\n")
}

/// A line of a rollout of the older format, as thread L's.
fn old_agent_line(at: &str) -> String {
    let line = json!({"timestamp": at, "type": "event_msg",
        "payload": {"type": "agent_message", "message": "Invented later words."}});
    format!("{line}\n")
}

#[test]
fn every_run_writes_the_threads_it_continues() {
    let dir = fixtures("again");
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None, None);
    assert_threads_first(&first);
    // Continue thread A mid-file in a later run.
    let path = rollout(&dir, A);
    let mut text = fs::read_to_string(&path).unwrap();
    text.truncate(text.rfind('\n').unwrap() + 1);
    text.push_str(&agent_line(A, 30, "2026-01-02T11:30:00.000Z", "z1"));
    fs::write(&path, &text).unwrap();
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert_eq!(second.keys(), vec![format!("{A}:tz:z1")]);
    assert_threads_first(&second);
    // The same thread line as before: every field kept, the current title.
    let again = second.threads()[0].clone();
    let before = first
        .threads()
        .into_iter()
        .rfind(|t| t["key"] == A)
        .unwrap()
        .clone();
    assert_eq!(again, before);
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
    // After every item: nothing at all.
    let none = collect_since(config.clone(), "2026-02-01T00:00:00Z", None);
    assert!(none.records().is_empty());
    assert!(none.threads().is_empty());
    // Before the threads of 2026 and after thread L of 2025.
    let since = "2026-01-01T00:00:00Z";
    let mid = collect_since(config.clone(), since, None);
    assert_threads_first(&mid);
    let newer: Vec<String> = all
        .keys()
        .into_iter()
        .filter(|k| !k.starts_with(L))
        .collect();
    assert_eq!(mid.keys(), newer);
    assert!(mid.threads().iter().all(|t| t["key"] != L));
    // In steps, the time stays in the cursor: the same keys.
    let input = json!({"config": config, "cursor": null, "follow": false, "since": since});
    assert_eq!(steps_from(input, 1), newer.iter().cloned().collect());
    // Later runs leave out a line of thread L from before `since` and
    // write a newer one, after the thread's line.
    let path = find_rollout(&dir, L);
    let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    write!(f, "{}", old_agent_line("2025-12-02T09:00:00.000Z")).unwrap();
    let later = collect(config.clone(), Some(&mid.cursor()), None);
    assert!(later.records().is_empty());
    write!(f, "{}", old_agent_line("2026-03-01T09:00:00.000Z")).unwrap();
    let newest = collect(config.clone(), Some(&later.cursor()), None);
    assert_eq!(newest.records().len(), 1);
    assert_eq!(newest.records()[0]["thread"], L);
    assert_threads_first(&newest);
    assert_eq!(newest.threads()[0]["started_by"], "person");
}

#[test]
fn a_rollout_changed_before_since_counts_as_read() {
    let dir = fixtures("since-file");
    let config = json!({"folder": dir});
    // Rollout A last changed long ago: with `since` after that, it counts
    // as read, though its lines say 2026.
    let path = rollout(&dir, A);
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
    assert!(run.threads().iter().all(|t| t["key"] != A));
}

/// A rollout of thread `id` whose person messages are `said`, one a minute
/// from 09:00 on 2026-01-03.
fn said_rollout(dir: &Path, id: &str, said: &[&str]) {
    let day = dir.join("sessions/2026/01/03");
    fs::create_dir_all(&day).unwrap();
    let meta = json!({"timestamp": "2026-01-03T09:00:00.000Z", "ordinal": 0, "type": "session_meta",
        "payload": {"id": id, "timestamp": "2026-01-03T09:00:00.000Z", "cwd": "/work/alpha",
                    "originator": "codex-tui", "source": "cli", "thread_source": "user",
                    "history_mode": "paginated"}});
    let mut text = format!("{meta}\n");
    for (i, words) in said.iter().enumerate() {
        let line = json!({"timestamp": format!("2026-01-03T09:{:02}:00.000Z", i + 1),
            "ordinal": i + 1, "type": "event_msg", "payload": {"type": "item_completed",
            "thread_id": id, "turn_id": format!("t{i}"), "item": {"type": "UserMessage",
            "id": format!("u{i}"), "content": [{"type": "text", "text": words}]}}});
        text.push_str(&format!("{line}\n"));
    }
    fs::write(
        day.join(format!("rollout-2026-01-03T09-00-00-{id}.jsonl")),
        text,
    )
    .unwrap();
}

#[test]
fn words_that_give_no_title_leave_it_to_the_next_message() {
    const N: &str = "00000009-0000-7000-8000-000000000009";
    let dir = fixtures("noted");
    said_rollout(
        &dir,
        N,
        &[
            "[App: rules for this turn.]\n\n## First run\n\n- Greet the owner.",
            "Rename the parser module.",
            "Keep the old name too.",
        ],
    );
    let config = json!({"folder": dir});
    let titles = |run: &Run| -> Vec<Value> {
        run.threads()
            .into_iter()
            .filter(|t| t["key"] == N)
            .map(|t| t["title"].clone())
            .collect()
    };
    // The note gives no title; the next message names the thread, once.
    let run = collect(config.clone(), None, None);
    assert_eq!(
        titles(&run),
        vec![Value::Null, json!("Rename the parser module.")]
    );
    // Both left out by `since`: the title is still the first that gives one.
    let run = collect_since(config, "2026-01-03T09:02:30Z", None);
    assert_eq!(titles(&run), vec![json!("Rename the parser module.")]);
}
