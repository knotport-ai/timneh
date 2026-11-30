//! Runs the adapter over a database built from the synthetic fixture.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use timneh_adapter_kit::sqlite::rusqlite::Connection;
use timneh_adapter_kit::{Value, json, serde_json, time};

const C1: &str = "c0000001-0000-4000-8000-000000000001";
const C2: &str = "c0000002-0000-4000-8000-000000000002";
const C3: &str = "c0000003-0000-4000-8000-000000000003";
const C4: &str = "c0000004-0000-4000-8000-000000000004";
const C5: &str = "c0000005-0000-4000-8000-000000000005";

fn all() -> BTreeSet<String> {
    keys(&[
        (C1, &[0, 4, 6, 7, 9]),
        (C2, &[0, 2]),
        (C3, &[0, 1]),
        (C4, &[0, 1]),
        (C5, &[0, 1]),
    ])
}

fn keys(list: &[(&str, &[i64])]) -> BTreeSet<String> {
    list.iter()
        .flat_map(|(c, steps)| steps.iter().map(move |s| format!("{c}:{s}")))
        .collect()
}

/// A folder holding `conversation_summaries.db` built from the fixture,
/// closed again.
fn fixture(name: &str, wal: bool) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("antigravity-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let c = db(&dir);
    let mode = if wal { "wal" } else { "delete" };
    c.query_row(&format!("PRAGMA journal_mode = {mode}"), [], |_| Ok(()))
        .unwrap();
    let sql = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/antigravity/conversation_summaries.sql");
    c.execute_batch(&fs::read_to_string(sql).unwrap()).unwrap();
    dir
}

fn db(dir: &Path) -> Connection {
    Connection::open(dir.join("conversation_summaries.db")).unwrap()
}

/// Marks conversation `id` changed now, as Antigravity does on every step.
fn touch(c: &Connection, id: &str, steps: i64) {
    let now = time::now_ms();
    c.execute(
        "UPDATE conversation_summaries SET last_modified_time = ?1, step_count = ?2 WHERE conversation_id = ?3",
        (time::rfc3339_ms(now), steps, id),
    )
    .unwrap();
    c.execute(
        "UPDATE conversations_fts SET last_modified_time = ?1, step_count = ?2
         WHERE rowid = (SELECT rowid FROM conversations_fts WHERE conversation_id = ?3 AND chunk_index = -1)",
        (now * 1_000_000, steps, id),
    )
    .unwrap();
}

/// Sets the agent's offsets and text of chunk `chunk` of `id`.
fn agent_text(c: &Connection, id: &str, chunk: i64, offsets: &str, body: &str) {
    c.execute(
        "UPDATE conversations_fts SET agent_step_byte_offsets = CAST(?1 AS BLOB), agent_body = ?2
         WHERE rowid = (SELECT rowid FROM conversations_fts WHERE conversation_id = ?3 AND chunk_index = ?4)",
        (offsets, body, id, chunk),
    )
    .unwrap();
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
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-antigravity-sessions"))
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

#[test]
fn what_was_said_in_order() {
    let dir = fixture("said", true);
    let run = collect(&json!({"folder": dir}), None, None);
    assert_eq!(run.keys(), all());
    // The person's and the agent's steps, in the order they were made.
    let c1: Vec<(i64, &str)> = run
        .records()
        .iter()
        .filter(|r| r["thread"] == C1)
        .map(|r| (r["seq"].as_i64().unwrap(), r["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        c1,
        vec![
            (0, "person"),
            (4, "agent"),
            (6, "agent"),
            (7, "person"),
            (9, "agent")
        ]
    );
    let first = run.record(&format!("{C1}:0"));
    assert_eq!(first["text"], "Draft the release notes.\nKeep them short.");
    assert!(
        first.get("occurred_at").is_none(),
        "steps keep no time of their own"
    );
    assert_eq!(run.record(&format!("{C1}:6"))["text"], "Here is a draft.");
    assert_eq!(
        run.record(&format!("{C1}:7"))["occurred_at"],
        "2026-01-02T10:00:09.000Z",
        "the last thing the person said has its time"
    );
    assert_eq!(
        run.record(&format!("{C1}:9"))["occurred_at"],
        "2026-01-02T10:00:10.000Z",
        "so has the last step"
    );
    assert_eq!(run.record(&format!("{C2}:0"))["role"], "peer");
    assert_eq!(
        run.record(&format!("{C3}:0"))["text"],
        "\u{8bf7}\u{628a}\u{6d4b}\u{8bd5}\u{8865}\u{4e0a}\u{3002}"
    );
    let t1 = run.thread(C1).unwrap();
    assert_eq!(
        t1,
        &json!({"key": C1, "title": "Release notes draft", "place": "/work/alpha",
                "client": "antigravity", "started_by": "person"})
    );
    let t2 = run.thread(C2).unwrap();
    assert_eq!(
        (
            t2["parent"].as_str(),
            t2["started_by"].as_str(),
            t2["title"].as_str()
        ),
        (Some(C1), Some("agent"), Some("Changelog summary"))
    );
    let t3 = run.thread(C3).unwrap();
    assert_eq!(
        (t3["title"].as_str(), t3["place"].as_str()),
        (Some("\u{6d4b}\u{8bd5}"), Some("/work/beta two"))
    );
    assert!(run.thread(C4).unwrap().get("place").is_none());
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

#[test]
fn again_and_one_new_step() {
    let dir = fixture("again", true);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let second = collect(&config, Some(&first.cursor()), None);
    assert!(second.records().is_empty(), "{:?}", second.keys());
    let c = db(&dir);
    agent_text(
        &c,
        C1,
        1,
        "[[8,0],[9,1],[10,18]]",
        "\nA shorter draft.\nOne more invented answer.\n",
    );
    touch(&c, C1, 11);
    drop(c);
    let third = collect(&config, Some(&second.cursor()), None);
    assert_eq!(third.keys(), keys(&[(C1, &[10])]));
    assert_eq!(
        third.record(&format!("{C1}:10"))["text"],
        "One more invented answer."
    );
    assert_eq!(third.thread(C1).unwrap()["title"], "Release notes draft");
    assert!(
        collect(&config, Some(&third.cursor()), None)
            .records()
            .is_empty()
    );
}

#[test]
fn a_changed_earlier_step_writes_the_conversation_again() {
    let dir = fixture("changed", true);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let c = db(&dir);
    agent_text(
        &c,
        C1,
        0,
        "[[4,0],[5,27],[6,28]]",
        "I will read the changelog.\n\nHere is another draft.\n",
    );
    touch(&c, C1, 10);
    drop(c);
    let second = collect(&config, Some(&first.cursor()), None);
    assert_eq!(second.keys(), keys(&[(C1, &[0, 4, 6, 7, 9])]));
    assert_eq!(
        second.record(&format!("{C1}:6"))["text"],
        "Here is another draft."
    );
}

#[test]
fn children_and_places() {
    let dir = fixture("filters", true);
    let without = collect(
        &json!({"folder": dir, "include_children": false}),
        None,
        None,
    );
    assert!(without.thread(C2).is_none());
    assert!(without.keys().iter().all(|k| !k.starts_with(C2)));
    let away = collect(
        &json!({"folder": dir, "exclude_places": ["/work/gamma/"]}),
        None,
        None,
    );
    assert!(away.thread(C5).is_none());
    assert!(away.keys().iter().all(|k| !k.starts_with(C5)));
}

#[test]
fn steps_of_one_lose_nothing() {
    let dir = fixture("steps", true);
    let config = json!({"folder": dir});
    let mut got = BTreeSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..100 {
        let run = collect(&config, cursor.as_deref(), Some(1));
        assert!(run.records().len() <= 1);
        for k in run.keys() {
            assert!(got.insert(k.clone()), "{k} written twice");
        }
        cursor = Some(run.cursor());
        if !run.more() {
            break;
        }
    }
    assert_eq!(got, all());
}

#[test]
fn since_leaves_out_what_came_before() {
    let dir = fixture("since", true);
    let config = json!({"folder": dir});
    let input =
        |since: &str| json!({"config": config, "cursor": null, "follow": false, "since": since});
    // C1 and C2 last changed before; the step of C3 the person said at
    // 10:00:29 has its time and is left out.
    let run = run_with(input("2026-01-02T10:00:29.200Z"));
    assert!(run.ok);
    assert_threads_first(&run);
    assert_eq!(
        run.keys(),
        keys(&[(C3, &[1]), (C4, &[0, 1]), (C5, &[0, 1])])
    );
    let threads: BTreeSet<&str> = run
        .threads()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(threads, [C3, C4, C5].into_iter().collect());
    let later = run_with(input("2026-02-01T00:00:00Z"));
    assert!(later.ok && later.records().is_empty() && later.threads().is_empty());
    let next = collect(&config, Some(&run.cursor()), None);
    assert!(next.records().is_empty());
}

#[test]
fn offsets_that_do_not_fit_leave_that_conversation_out() {
    let dir = fixture("damaged", true);
    let c = db(&dir);
    agent_text(&c, C4, 0, "[[1,0],[2,99]]", "An answer.\n\n");
    drop(c);
    let run = collect(&json!({"folder": dir}), None, None);
    assert!(run.keys().iter().all(|k| !k.starts_with(C4)));
    assert_eq!(run.keys().len(), all().len() - 2);
    assert!(run.stderr.contains("1 conversations have step offsets"));
    assert!(!run.stderr.contains("answer"));
}

#[test]
fn a_write_transaction_held_elsewhere_does_not_stop_reading() {
    let dir = fixture("writer", true);
    let config = json!({"folder": dir});
    let first = collect(&config, None, None);
    let w = db(&dir);
    w.execute_batch("BEGIN IMMEDIATE").unwrap();
    agent_text(
        &w,
        C1,
        1,
        "[[8,0],[9,1],[10,18]]",
        "\nA shorter draft.\nNot committed yet.\n",
    );
    touch(&w, C1, 11);
    let during = collect(&config, Some(&first.cursor()), None);
    assert!(during.records().is_empty(), "only what was committed");
    w.execute_batch("COMMIT").unwrap();
    let after = collect(&config, Some(&during.cursor()), None);
    assert_eq!(after.keys(), keys(&[(C1, &[10])]));
}

#[test]
fn a_locked_database_fails_cleanly() {
    let dir = fixture("locked", false);
    let w = db(&dir);
    w.execute_batch("BEGIN EXCLUSIVE; UPDATE conversation_summaries SET title = 'x' WHERE conversation_id = 'none'")
        .unwrap();
    let run = run_with(json!({"config": {"folder": dir}, "cursor": null, "follow": false}));
    assert!(!run.ok);
    assert!(run.records().is_empty());
    assert_eq!(run.lines.last().unwrap()["error"]["code"], "source_busy");
    w.execute_batch("ROLLBACK").unwrap();
    assert_eq!(collect(&json!({"folder": dir}), None, None).keys(), all());
}

#[test]
fn the_database_is_left_as_it_was() {
    let dir = fixture("untouched", true);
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
    let dir = fixture("check", true);
    let check = |config: Value| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-antigravity-sessions"))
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
