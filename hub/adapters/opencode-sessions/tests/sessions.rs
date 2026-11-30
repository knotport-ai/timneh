//! Runs the adapter over a database built from the synthetic fixture.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use timneh_adapter_kit::sqlite::rusqlite::Connection;
use timneh_adapter_kit::{Value, json, serde_json, time};

const S1: &str = "ses_alpha_main";
const S2: &str = "ses_alpha_child";
const S3: &str = "ses_beta_main";
const S4: &str = "ses_gamma_main";
/// 2026-01-02T10:00:00Z, the fixture's first moment.
const T0: i64 = 1767348000000;

const ALL: &[&str] = &[
    "prt_a01", "prt_a06", "prt_a07", "prt_a08", "prt_a11", "prt_a12", "prt_a14", "prt_b01",
    "prt_b02", "prt_b03", "prt_c01", "prt_d01", "prt_d02",
];

/// Which sets of tables a fixture keeps.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// `session`, `message` and `part` only.
    Old,
    /// `session_v2` and `session_message` only.
    New,
    Both,
}
use Set::{Both, New, Old};

/// A folder holding `opencode.db` built from the fixture, closed again,
/// with the sets of tables `set` names. The replies in S3 and S6 are still
/// being written unless `cold`: they changed a moment ago.
fn fixture(name: &str, wal: bool, cold: bool, set: Set) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("opencode-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let c = Connection::open(dir.join("opencode.db")).unwrap();
    let mode = if wal { "wal" } else { "delete" };
    c.query_row(&format!("PRAGMA journal_mode = {mode}"), [], |_| Ok(()))
        .unwrap();
    let sql = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/opencode/opencode.sql");
    c.execute_batch(&fs::read_to_string(sql).unwrap()).unwrap();
    if !cold {
        let now = time::now_ms();
        c.execute(
            "UPDATE part SET time_updated = ?1 WHERE id IN ('prt_c02', 'prt_c03')",
            [now],
        )
        .unwrap();
        c.execute(
            "UPDATE session_message SET time_updated = ?1 WHERE id = 'msg_f02'",
            [now],
        )
        .unwrap();
    }
    c.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    match set {
        Old => c
            .execute_batch("DROP TABLE session_message; DROP TABLE session_v2")
            .unwrap(),
        New => c
            .execute_batch("DROP TABLE part; DROP TABLE message; DROP TABLE session")
            .unwrap(),
        Both => {}
    }
    dir
}

fn db(dir: &Path) -> Connection {
    Connection::open(dir.join("opencode.db")).unwrap()
}

struct Run {
    lines: Vec<Value>,
    stderr: String,
    ok: bool,
}

impl Run {
    fn records(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("record")).collect()
    }
    fn threads(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("thread")).collect()
    }
    fn keys(&self) -> BTreeSet<String> {
        self.records()
            .iter()
            .map(|r| r["key"].as_str().unwrap().to_string())
            .collect()
    }
    fn record(&self, key: &str) -> &Value {
        self.records()
            .into_iter()
            .find(|r| r["key"] == key)
            .unwrap_or_else(|| panic!("{key} missing"))
    }
    fn thread(&self, key: &str) -> Option<&Value> {
        self.threads().into_iter().rfind(|t| t["key"] == key)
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
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-opencode-sessions"))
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
    let ok = child.wait().unwrap().success();
    drop(stdin);
    let lines = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    Run { lines, stderr, ok }
}

fn collect(config: &Value, cursor: Option<&str>, limit: Option<u64>) -> Run {
    let run =
        run_with(json!({"config": config, "cursor": cursor, "limit": limit, "follow": false}));
    assert!(run.ok, "collect failed: {}", run.stderr);
    assert_threads_first(&run);
    run
}

/// Every record's thread has a thread line with `started_by` earlier in
/// the same run.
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

fn keys(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|k| k.to_string()).collect()
}

#[test]
fn what_was_said() {
    let dir = fixture("said", true, false, Old);
    let run = collect(&json!({"folder": dir}), None, None);
    assert_eq!(run.keys(), keys(ALL));
    let texts: String = run
        .records()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for leaked in [
        "Invented reasoning",
        "synthetic",
        "invented output",
        "invented command",
        "invented title",
        "invented error",
        "still streaming",
    ] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
        assert!(!run.stderr.contains(leaked), "{leaked} on standard error");
    }
    let a01 = run.record("prt_a01");
    assert_eq!(
        (a01["role"].as_str(), a01["text"].as_str()),
        (Some("person"), Some("Add a health check endpoint."))
    );
    assert_eq!(
        (a01["thread"].as_str(), a01["seq"].as_i64()),
        (Some(S1), Some(T0 + 100))
    );
    assert_eq!(a01["occurred_at"], "2026-01-02T10:00:00.000Z");
    assert_eq!(run.record("prt_a06")["role"], "agent");
    assert_eq!(
        run.record("prt_a06")["occurred_at"],
        "2026-01-02T10:00:02.000Z"
    );
    assert_eq!(
        run.record("prt_a07")["data"],
        json!({"tool": "bash", "outcome": "ok", "duration_ms": 1000, "exit_code": 0})
    );
    assert_eq!(run.record("prt_a07")["ends_at"], "2026-01-02T10:00:04.000Z");
    assert_eq!(
        run.record("prt_a08")["data"],
        json!({"tool": "read", "outcome": "error", "duration_ms": 500})
    );
    let summary = run.record("prt_a14");
    assert_eq!(
        (summary["role"].as_str(), summary["sensitivity"].as_str()),
        (Some("system"), Some("sensitive"))
    );
    assert_eq!(
        run.record("prt_b01")["role"],
        "peer",
        "a child session's prompt comes from its parent"
    );
    assert_eq!(
        run.record("prt_c01")["text"],
        "\u{8bf7}\u{628a}\u{6d4b}\u{8bd5}\u{8865}\u{4e0a}\u{3002}"
    );
    let s1 = run.thread(S1).unwrap();
    assert_eq!(s1["title"], "Health check endpoint");
    assert_eq!(
        (s1["place"].as_str(), s1["client"].as_str()),
        (Some("/work/alpha"), Some("opencode"))
    );
    assert_eq!(
        (s1["started_by"].as_str(), s1["started_at"].as_str()),
        (Some("person"), Some("2026-01-02T10:00:00.000Z"))
    );
    let s2 = run.thread(S2).unwrap();
    assert_eq!(
        (s2["parent"].as_str(), s2["started_by"].as_str()),
        (Some(S1), Some("agent"))
    );
    assert_eq!(
        run.thread(S3).unwrap()["title"],
        "\u{6d4b}\u{8bd5}\u{8865}\u{5168}"
    );
    // The reply still being written waits in the cursor.
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["q"], json!(["prt_c02", "prt_c03"]));
}

#[test]
fn again_and_one_new_message() {
    let dir = fixture("again", true, false, Old);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let second = collect(&config, Some(&first.cursor()), None);
    assert!(second.records().is_empty(), "{:?}", second.keys());
    let now = time::now_ms();
    let c = db(&dir);
    c.execute(
        "INSERT INTO message (id, session_id, time_created, time_updated, data) VALUES ('msg_a06', ?1, ?2, ?2, ?3)",
        (S1, now, json!({"role": "user", "time": {"created": now}}).to_string()),
    )
    .unwrap();
    c.execute(
        "INSERT INTO part (id, message_id, session_id, time_created, time_updated, data) VALUES ('prt_a15', 'msg_a06', ?1, ?2, ?2, ?3)",
        (S1, now, json!({"type": "text", "text": "One more invented request."}).to_string()),
    )
    .unwrap();
    drop(c);
    let third = collect(&config, Some(&second.cursor()), None);
    assert_eq!(third.keys(), keys(&["prt_a15"]));
    assert_eq!(third.thread(S1).unwrap()["title"], "Health check endpoint");
    let fourth = collect(&config, Some(&third.cursor()), None);
    assert!(fourth.records().is_empty());
}

#[test]
fn a_finished_reply_is_written_then() {
    let dir = fixture("finish", true, false, Old);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let now = time::now_ms();
    let c = db(&dir);
    c.execute(
        "UPDATE part SET time_updated = ?1, data = json_set(data, '$.state.status', 'completed', '$.state.time.end', ?2) WHERE id = 'prt_c02'",
        [now, T0 + 42_400],
    )
    .unwrap();
    c.execute(
        "UPDATE part SET time_updated = ?1, data = json_set(data, '$.text', 'Invented words, finished.', '$.time.end', ?1) WHERE id = 'prt_c03'",
        [now],
    )
    .unwrap();
    drop(c);
    let second = collect(&config, Some(&first.cursor()), None);
    assert_eq!(second.keys(), keys(&["prt_c02", "prt_c03"]));
    assert_eq!(
        second.record("prt_c02")["data"],
        json!({"tool": "bash", "outcome": "ok", "duration_ms": 400})
    );
    assert_eq!(
        second.record("prt_c03")["text"],
        "Invented words, finished."
    );
    let c: Value = serde_json::from_str(&second.cursor()).unwrap();
    assert!(c.get("q").is_none(), "nothing waits");
    assert!(
        collect(&config, Some(&second.cursor()), None)
            .records()
            .is_empty()
    );
}

#[test]
fn an_abandoned_reply_is_written_as_it_is() {
    let dir = fixture("cold", true, true, Old);
    let run = collect(&json!({"folder": dir}), None, None);
    assert_eq!(
        run.record("prt_c02")["data"],
        json!({"tool": "bash", "outcome": "no_result"})
    );
    assert_eq!(
        run.record("prt_c03")["text"],
        "Invented words still streaming"
    );
}

#[test]
fn children_and_places() {
    let dir = fixture("filters", true, false, Old);
    let without = collect(
        &json!({"folder": dir, "include_children": false}),
        None,
        None,
    );
    assert!(without.threads().iter().all(|t| t["key"] != S2));
    assert!(without.keys().iter().all(|k| !k.starts_with("prt_b")));
    let away = collect(
        &json!({"folder": dir, "exclude_places": ["/work/gamma/"]}),
        None,
        None,
    );
    assert!(away.threads().iter().all(|t| t["key"] != S4));
    assert!(away.keys().iter().all(|k| !k.starts_with("prt_d")));
}

#[test]
fn steps_of_one_lose_nothing() {
    let dir = fixture("steps", true, false, Old);
    let config = json!({"folder": dir});
    let mut all = BTreeSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..100 {
        let run = collect(&config, cursor.as_deref(), Some(1));
        assert!(run.records().len() <= 1);
        all.extend(run.keys());
        cursor = Some(run.cursor());
        if !run.more() {
            break;
        }
    }
    assert_eq!(all, keys(ALL));
}

#[test]
fn since_leaves_out_what_came_before() {
    let dir = fixture("since", true, false, Old);
    let config = json!({"folder": dir});
    let input =
        |since: &str| json!({"config": config, "cursor": null, "follow": false, "since": since});
    let run = run_with(input("2026-01-02T10:00:25Z"));
    assert!(run.ok);
    assert_threads_first(&run);
    assert_eq!(
        run.keys(),
        keys(&["prt_a14", "prt_c01", "prt_d01", "prt_d02"])
    );
    let threads: BTreeSet<&str> = run
        .threads()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(threads, [S1, S3, S4].into_iter().collect());
    let later = run_with(input("2026-02-01T00:00:00Z"));
    assert!(later.ok && later.records().is_empty());
    // The start time stays in the cursor.
    let next = collect(&config, Some(&run.cursor()), None);
    assert!(next.records().is_empty());
}

#[test]
fn a_write_transaction_held_elsewhere_does_not_stop_reading() {
    let dir = fixture("writer", true, false, Old);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let w = db(&dir);
    w.execute_batch("BEGIN IMMEDIATE").unwrap();
    let now = time::now_ms();
    w.execute(
        "INSERT INTO part (id, message_id, session_id, time_created, time_updated, data) VALUES ('prt_a16', 'msg_a03', ?1, ?2, ?2, ?3)",
        (S1, now, json!({"type": "text", "text": "Not committed yet."}).to_string()),
    )
    .unwrap();
    let during = collect(&config, Some(&first.cursor()), None);
    assert!(during.records().is_empty(), "only what was committed");
    w.execute_batch("COMMIT").unwrap();
    let after = collect(&config, Some(&during.cursor()), None);
    assert_eq!(after.keys(), keys(&["prt_a16"]));
}

#[test]
fn a_locked_database_fails_cleanly() {
    let dir = fixture("locked", false, false, Old);
    let w = db(&dir);
    w.execute_batch("BEGIN EXCLUSIVE; UPDATE session SET title = 'x' WHERE id = 'none'")
        .unwrap();
    let run = run_with(json!({"config": {"folder": dir}, "cursor": null, "follow": false}));
    assert!(!run.ok);
    assert!(run.records().is_empty());
    assert_eq!(run.lines.last().unwrap()["error"]["code"], "source_busy");
    w.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        collect(&json!({"folder": dir}), None, None).keys(),
        keys(ALL)
    );
}

#[test]
fn the_database_is_left_as_it_was() {
    let dir = fixture("untouched", true, false, Old);
    let listing = || {
        let mut v: Vec<(String, u64, std::time::SystemTime)> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| {
                let md = e.metadata().unwrap();
                (
                    e.file_name().to_string_lossy().into_owned(),
                    md.len(),
                    md.modified().unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let before = listing();
    assert_eq!(before.len(), 1, "only the database");
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    collect(&config, Some(&first.cursor()), None);
    assert_eq!(listing(), before);
}

#[test]
fn check_and_bad_settings() {
    let dir = fixture("check", true, false, Old);
    let check = |config: Value| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-opencode-sessions"))
            .arg("check")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{}", json!({"config": config})).unwrap();
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        child.wait().unwrap();
        serde_json::from_str::<Value>(out.trim()).unwrap()
    };
    assert_eq!(check(json!({"folder": dir})), json!({"ok": true}));
    assert_eq!(check(json!({"folder": dir.join("none")}))["ok"], false);
    let run = run_with(json!({"config": {"folders": [dir]}, "cursor": null}));
    assert!(!run.ok);
    assert_eq!(run.lines.last().unwrap()["error"]["code"], "invalid_config");
}

/// What the newer tables give beyond the turns the older ones also hold.
const NEWER: &[&str] = &[
    "msg_a07:0",
    "msg_a08:1",
    "msg_a08:2",
    "msg_a08:3",
    "msg_e01:0",
    "msg_e02:0",
    "msg_e02:1",
    "msg_e02:2",
    "msg_e04:0",
    "msg_f01:0",
    "msg_f02:0",
];
const S5: &str = "ses_delta_main";
const S6: &str = "ses_delta_child";

/// Collects in steps of `limit` until the source has no more; every key
/// once.
fn stepped(config: &Value, limit: u64) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..200 {
        let run = collect(config, cursor.as_deref(), Some(limit));
        assert!(run.records().len() as u64 <= limit);
        for k in run.keys() {
            assert!(all.insert(k.clone()), "{k} written twice");
        }
        cursor = Some(run.cursor());
        if !run.more() {
            break;
        }
    }
    all
}

#[test]
fn the_newer_tables_alone() {
    let dir = fixture("newer", true, false, New);
    let config = json!({"folder": dir});
    let run = collect(&config, None, None);
    let mut expected = keys(NEWER);
    expected.extend(keys(&["msg_a01:0", "msg_a02:0", "msg_a02:1"]));
    assert_eq!(run.keys(), expected);
    let texts: String = run
        .records()
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for leaked in [
        "Invented reasoning",
        "synthetic",
        "system words",
        "invented output",
    ] {
        assert!(!texts.contains(leaked), "{leaked} leaked");
    }
    let a07 = run.record("msg_a07:0");
    assert_eq!(
        (
            a07["role"].as_str(),
            a07["text"].as_str(),
            a07["seq"].as_i64()
        ),
        (
            Some("person"),
            Some("Also add a readiness check."),
            Some(T0 + 100_000)
        )
    );
    // A text block has the time of the latest block before it.
    let said = run.record("msg_a08:3");
    assert_eq!(
        (
            said["role"].as_str(),
            said["seq"].as_i64(),
            said["occurred_at"].as_str()
        ),
        (
            Some("agent"),
            Some(T0 + 102_000),
            Some("2026-01-02T10:01:42.000Z")
        )
    );
    assert_eq!(run.record("msg_a08:1")["seq"], T0 + 101_100);
    let bash = run.record("msg_a08:2");
    assert_eq!(
        bash["data"],
        json!({"tool": "bash", "outcome": "ok", "duration_ms": 800, "exit_code": 0})
    );
    assert_eq!(
        (bash["occurred_at"].as_str(), bash["ends_at"].as_str()),
        (
            Some("2026-01-02T10:01:42.200Z"),
            Some("2026-01-02T10:01:43.000Z")
        )
    );
    assert_eq!(
        run.record("msg_e02:1")["data"],
        json!({"tool": "read", "outcome": "error", "duration_ms": 500})
    );
    let summary = run.record("msg_e04:0");
    assert_eq!(
        (summary["role"].as_str(), summary["sensitivity"].as_str()),
        (Some("system"), Some("sensitive"))
    );
    assert_eq!(run.record("msg_f01:0")["role"], "peer");
    let s6 = run.thread(S6).unwrap();
    assert_eq!(
        (
            s6["parent"].as_str(),
            s6["started_by"].as_str(),
            s6["place"].as_str()
        ),
        (Some(S5), Some("agent"), Some("/work/delta"))
    );
    assert_eq!(run.thread(S1).unwrap()["title"], "Health check endpoint");
    // The reply still being written waits at its last words.
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["r"], json!([["msg_f02", 1]]));
    assert!(
        collect(&config, Some(&run.cursor()), None)
            .records()
            .is_empty()
    );
    assert_eq!(stepped(&config, 1), expected);
}

#[test]
fn both_sets_give_each_turn_once() {
    let dir = fixture("both", true, false, Both);
    let config = json!({"folder": dir});
    let run = collect(&config, None, None);
    let mut expected = keys(ALL);
    expected.extend(keys(NEWER));
    assert_eq!(run.keys(), expected);
    assert!(
        run.keys()
            .iter()
            .all(|k| !k.starts_with("msg_a01") && !k.starts_with("msg_a02")),
        "a turn the older tables hold is not read again from the newer ones"
    );
    let threads: BTreeSet<&str> = run
        .threads()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(threads, [S1, S2, S3, S4, S5, S6].into_iter().collect());
    assert!(
        collect(&config, Some(&run.cursor()), None)
            .records()
            .is_empty()
    );
    assert_eq!(stepped(&config, 1), expected);
    assert_eq!(stepped(&config, 4), expected);
}

#[test]
fn a_session_continued_in_the_newer_tables() {
    let dir = fixture("continued", true, false, Both);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let now = time::now_ms();
    let c = db(&dir);
    c.execute(
        "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data)
         VALUES ('msg_a10', ?1, 'user', 10, ?2, ?2, ?3)",
        (
            S1,
            now,
            json!({"text": "One more invented request.", "time": {"created": now}}).to_string(),
        ),
    )
    .unwrap();
    drop(c);
    let second = collect(&config, Some(&first.cursor()), None);
    assert_eq!(second.keys(), keys(&["msg_a10:0"]));
    assert_eq!(second.thread(S1).unwrap()["title"], "Health check endpoint");
}

#[test]
fn a_waiting_turn_is_written_once_finished() {
    let dir = fixture("turn-finish", true, false, Both);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    assert!(first.record("msg_f02:0")["data"]["outcome"] == "ok");
    let now = time::now_ms();
    let c = db(&dir);
    c.execute(
        "UPDATE session_message SET time_updated = ?1,
                data = json_set(data, '$.time.completed', ?1, '$.content[1].text', 'Two files found.')
         WHERE id = 'msg_f02'",
        [now],
    )
    .unwrap();
    drop(c);
    let second = collect(&config, Some(&first.cursor()), None);
    assert_eq!(second.keys(), keys(&["msg_f02:1"]));
    assert_eq!(second.record("msg_f02:1")["text"], "Two files found.");
    let c: Value = serde_json::from_str(&second.cursor()).unwrap();
    assert!(c.get("r").is_none(), "nothing waits");
    // Left unfinished for hours, the words are written as they are.
    let cold = collect(
        &json!({"folder": fixture("turn-cold", true, true, New)}),
        None,
        None,
    );
    assert_eq!(cold.record("msg_f02:1")["text"], "Two files so far");
}

#[test]
fn a_cursor_from_before_reads_only_the_newer_tables() {
    let dir = fixture("upgrade", true, false, Both);
    let config = json!({"folder": dir});
    let before = collect(&config, None, None);
    // The cursor the version that read only the older tables wrote: the
    // same, without the newer tables' parts.
    let mut old: Value = serde_json::from_str(&before.cursor()).unwrap();
    for k in ["m", "w", "r"] {
        old.as_object_mut().unwrap().remove(k);
    }
    let after = collect(&config, Some(&old.to_string()), None);
    assert_eq!(after.keys(), keys(NEWER));
    assert!(
        collect(&config, Some(&after.cursor()), None)
            .records()
            .is_empty()
    );
}

#[test]
fn either_set_alone_passes_check() {
    for set in [Old, New, Both] {
        let dir = fixture("check-sets", true, false, set);
        let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-opencode-sessions"))
            .arg("check")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"config": {"folder": dir}})
        )
        .unwrap();
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        child.wait().unwrap();
        assert_eq!(out.trim(), r#"{"ok":true}"#);
    }
}
