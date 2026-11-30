//! Runs the adapter over a copy of the synthetic fixtures.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use timneh_adapter_kit::{Value, json, serde_json};

const C1: &str = "conv-000000000000000000000001";
const C2: &str = "conv-000000000000000000000002";
const C3: &str = "conv-000000000000000000000003";
const BIN: &str = env!("CARGO_BIN_EXE_timneh-adapter-kimi-sessions");

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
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

/// A copy of the fixtures; returns the data folder the adapter reads.
fn fixtures(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("kimi-{name}"));
    let _ = fs::remove_dir_all(&dir);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/kimi"),
        &dir,
    );
    dir.join("kimi-desktop/daimon-share/daimon")
}

fn transcript(data: &Path, day: &str, conv: &str) -> PathBuf {
    data.join("agents/main/memory/transcripts/days")
        .join(day)
        .join(format!("{conv}.jsonl"))
}

fn titles_file(data: &Path) -> PathBuf {
    data.join("../../kimi-agent/conversation-titles.json")
}

fn conv_key(n: &str) -> String {
    format!("agent:main:main:conversation:00000000-0000-4000-8000-0000000000{n}")
}

fn line(conv: &str, n: &str, role: &str, text: &str, ts: &str) -> Value {
    let kind = if role == "user" { "user" } else { "assistant" };
    json!({"role": role, "content": text, "ts": ts, "meta": {"agentId": "main",
        "conversationKey": conv_key(n), "sessionId": conv, "messageId": format!("2:{kind}:0"),
        "sourceType": format!("kimi-code:{kind}:text"), "turnId": "2"}})
}

fn append(path: &Path, line: Value) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(f, "{line}").unwrap();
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
    let data = fixtures("said");
    let run = collect(json!({"folder": data}), None, None);
    assert_threads_first(&run);
    let texts: String = run
        .records()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for leaked in ["must never be emitted", "Invented", "still being written"] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
    }
    let first = run.record(&format!("{C1}:2026-01-06:b0")).unwrap();
    assert_eq!(
        (first["role"].as_str(), first["text"].as_str()),
        (
            Some("person"),
            Some("The deploy script fails on the second step.")
        )
    );
    assert_eq!(first["occurred_at"], "2026-01-06T09:00:00.000Z");
    let later = run.record(&format!("{C1}:2026-01-07:b0")).unwrap();
    assert_eq!(
        later["text"],
        "\u{8fd8}\u{662f}\u{5931}\u{8d25}\u{4e86}\u{3002}"
    );
    assert_eq!(
        run.record(&format!("{C1}:tool_bash_0001")).unwrap()["data"],
        json!({"tool": "Bash", "outcome": "ok"})
    );
    assert_eq!(
        run.record(&format!("{C1}:tool_write_0001")).unwrap()["data"],
        json!({"tool": "Write", "outcome": "error"})
    );
    assert_eq!(run.keys().len(), 11, "nine messages and two activities");
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

#[test]
fn one_thread_per_conversation() {
    let data = fixtures("threads");
    let run = collect(json!({"folder": data}), None, None);
    let keys: BTreeSet<&str> = run
        .threads()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, [C1, C2, C3].into_iter().collect());
    let c1 = run.last_thread(C1);
    assert_eq!(c1["title"], "Deploy script fix", "the titles file names it");
    assert_eq!(
        (c1["place"].as_str(), c1["client"].as_str()),
        (Some("/work/kappa"), Some("kimi-desktop"))
    );
    assert_eq!(
        (c1["started_by"].as_str(), c1["started_at"].as_str()),
        (Some("person"), Some("2026-01-06T09:00:00.000Z"))
    );
    // Both days are one thread, the later day after the earlier one.
    let seqs = |day: &str| -> Vec<i64> {
        run.records()
            .iter()
            .filter(|r| r["thread"] == C1 && r["key"].as_str().unwrap().contains(day))
            .map(|r| r["seq"].as_i64().unwrap())
            .collect()
    };
    let (d1, d2) = (seqs("2026-01-06"), seqs("2026-01-07"));
    assert!(!d1.is_empty() && !d2.is_empty());
    assert!(d1.iter().max() < d2.iter().min());
    let c2 = run.last_thread(C2);
    assert_eq!(
        (c2["title"].as_str(), c2["place"].as_str()),
        (Some("Draft the weekly report."), Some("/work/lambda"))
    );
    let c3 = run.last_thread(C3);
    assert_eq!(
        (c3["started_by"].as_str(), c3.get("place")),
        (Some("agent"), None)
    );
    let away = collect(
        json!({"folder": data, "exclude_places": ["/work/kappa/"]}),
        None,
        None,
    );
    assert!(away.threads().iter().all(|t| t["key"] != C1));
    assert!(away.records().iter().all(|r| r["thread"] != C1));
}

#[test]
fn a_second_run_emits_nothing_new() {
    let data = fixtures("again");
    let config = json!({"folder": data});
    let first = collect(config.clone(), None, None);
    let second = collect(config, Some(&first.cursor()), None);
    assert!(second.records().is_empty());
    assert!(second.threads().is_empty());
    assert!(!second.more());
}

#[test]
fn growing_files_emit_only_new_lines() {
    let data = fixtures("growth");
    let config = json!({"folder": data});
    let first = collect(config.clone(), None, None);
    // Finish the half-written line and say more on a later day.
    let c3 = transcript(&data, "2026-01-07", C3);
    let mut text = fs::read_to_string(&c3).unwrap();
    text.truncate(text.rfind('\n').unwrap() + 1);
    let done = line(
        C3,
        "c3",
        "assistant",
        "Another day, then.",
        "2026-01-07T08:01:10.000Z",
    );
    text.push_str(&format!("{done}\n"));
    fs::write(&c3, &text).unwrap();
    let c1 = transcript(&data, "2026-01-07", C1);
    let before = fs::metadata(&c1).unwrap().len();
    append(
        &c1,
        line(
            C1,
            "c1",
            "assistant",
            "Found it.",
            "2026-01-07T01:00:20.000Z",
        ),
    );
    let c2 = transcript(&data, "2026-01-08", C2);
    fs::create_dir_all(c2.parent().unwrap()).unwrap();
    fs::write(
        &c2,
        format!(
            "{}\n",
            line(
                C2,
                "c2",
                "user",
                "One more section.",
                "2026-01-08T09:00:00.000Z"
            )
        ),
    )
    .unwrap();
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert_threads_first(&second);
    let mut keys = second.keys();
    keys.sort();
    let c3_offset = text.len() - format!("{done}\n").len();
    let mut want = vec![
        format!("{C1}:2026-01-07:b{before}"),
        format!("{C2}:2026-01-08:b0"),
        format!("{C3}:2026-01-07:b{c3_offset}"),
    ];
    want.sort();
    assert_eq!(keys, want, "only the new lines");
    // A thread continued on a new day is described as on its first day.
    assert_eq!(second.last_thread(C2), first.last_thread(C2));
    let third = collect(config, Some(&second.cursor()), None);
    assert!(third.records().is_empty());
}

#[test]
fn a_new_title_rewrites_the_thread_line() {
    let data = fixtures("titles");
    let config = json!({"folder": data});
    let first = collect(config.clone(), None, None);
    let titles = json!({conv_key("c1"): "Deploy script fixed", conv_key("c2"): "Weekly report"});
    fs::write(titles_file(&data), titles.to_string()).unwrap();
    set_time(
        &titles_file(&data),
        SystemTime::now() + Duration::from_secs(1),
    );
    let second = collect(config.clone(), Some(&first.cursor()), None);
    assert!(second.records().is_empty(), "a title is not a record");
    let renamed: BTreeSet<(String, String)> = second
        .threads()
        .iter()
        .map(|t| {
            assert!(t["started_by"].is_string());
            (
                t["key"].as_str().unwrap().to_string(),
                t["title"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let want: BTreeSet<(String, String)> = [
        (C1.to_string(), "Deploy script fixed".to_string()),
        (C2.to_string(), "Weekly report".to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(renamed, want);
    let third = collect(config, Some(&second.cursor()), None);
    assert!(third.threads().is_empty());
}

#[test]
fn steps_lose_nothing() {
    let data = fixtures("steps");
    let config = json!({"folder": data});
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
fn cold_files_settle() {
    let data = fixtures("cold");
    let copied_at = Instant::now();
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let mut stack = vec![data.clone()];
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
    let run = collect(json!({"folder": data}), None, None);
    assert_eq!(run.keys().len(), 11);
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    let fc = c["f"].as_object().unwrap().values().next().unwrap().clone();
    assert_eq!(
        fc["a"].as_object().unwrap().len(),
        0,
        "no offsets for cold files"
    );
    let again = collect(json!({"folder": data}), Some(&run.cursor()), None);
    assert!(again.records().is_empty());
    assert!(again.threads().is_empty());
}

#[test]
fn since_leaves_out_what_came_before() {
    let data = fixtures("since");
    let config = json!({"folder": data});
    let all = collect(config.clone(), None, None);
    let none = collect_since(config.clone(), "2026-02-01T00:00:00Z");
    assert!(none.records().is_empty());
    assert!(none.threads().is_empty());
    let since = "2026-01-06T10:00:00.000Z";
    let mid = collect_since(config.clone(), since);
    assert_threads_first(&mid);
    let newer: BTreeSet<String> = all
        .records()
        .iter()
        .filter(|r| r["occurred_at"].as_str().is_some_and(|t| t >= since))
        .map(|r| r["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(mid.keys().into_iter().collect::<BTreeSet<_>>(), newer);
    // The thread line describes the conversation from its first day.
    let c1 = mid.last_thread(C1);
    assert_eq!(c1["started_at"], "2026-01-06T09:00:00.000Z");
    assert_eq!(c1["title"], "Deploy script fix");
    // Later runs keep the start time: an older line stays out.
    let c2 = transcript(&data, "2026-01-06", C2);
    append(
        &c2,
        line(C2, "c2", "assistant", "Older.", "2026-01-06T09:30:00.000Z"),
    );
    let later = collect(config, Some(&mid.cursor()), None);
    assert!(later.records().is_empty());
}

#[test]
fn follow_a_new_conversation() {
    let data = fixtures("follow");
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
        json!({"config": {"folder": data}, "cursor": null, "follow": true})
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
    // A new conversation on a day that had no folder.
    let c4 = "conv-000000000000000000000004";
    let path = transcript(&data, "2026-01-09", c4);
    let t0 = Instant::now();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let first = line(
        c4,
        "c4",
        "user",
        "A new conversation.",
        "2026-01-09T09:00:00.000Z",
    );
    fs::write(&path, format!("{first}\n")).unwrap();
    let mut seen = false;
    let mut delay = None;
    while let Ok((at, v)) = rx.recv_timeout(Duration::from_secs(5)) {
        if v["record"]["key"] == format!("{c4}:2026-01-09:b0") {
            seen = true;
        } else if seen && v.get("cursor").is_some() {
            delay = Some(at - t0);
            break;
        }
    }
    drop(stdin);
    let _ = child.wait();
    let d = delay.expect("the new conversation is emitted");
    assert!(d <= Duration::from_secs(2), "took {d:?}");
}
