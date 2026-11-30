//! Side chats over copies of the synthetic fixtures: a side chat's file
//! replays the session it was opened from, under that session's id.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use timneh_adapter_kit::{Value, json, serde_json};

const S1: &str = "aaaaaaaa-0000-4000-8000-000000000001";
/// Side chats opened from S1, in `fixtures/claude-side`.
const S4: &str = "aaaaaaaa-0000-4000-8000-000000000004";
const S5: &str = "aaaaaaaa-0000-4000-8000-000000000005";

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(rel)
}

/// Copies a folder; files count as written now.
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let dest = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &dest);
            continue;
        }
        fs::copy(&p, &dest).unwrap();
        fs::File::options()
            .write(true)
            .open(&dest)
            .unwrap()
            .set_modified(SystemTime::now())
            .unwrap();
    }
}

/// A copy of the Claude Code fixtures, with the side chats when `side`.
fn fixtures(name: &str, side: bool) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("claude-side-{name}"));
    let _ = fs::remove_dir_all(&dir);
    copy_dir(&fixture("claude"), &dir);
    if side {
        copy_dir(&fixture("claude-side"), &dir);
    }
    dir
}

fn main_file(dir: &Path, session: &str) -> PathBuf {
    dir.join("projects")
        .join("-work-beta")
        .join(format!("{session}.jsonl"))
}

struct Run {
    lines: Vec<Value>,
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
    /// The last thread line of `key`.
    fn thread(&self, key: &str) -> Value {
        self.threads()
            .into_iter()
            .rfind(|t| t["key"] == key)
            .unwrap_or_else(|| panic!("no thread line for {key}"))
            .clone()
    }
    /// Every record's thread has a thread line earlier in the run.
    fn assert_threads_first(&self) {
        let mut seen = BTreeSet::new();
        for l in &self.lines {
            if let Some(t) = l.get("thread") {
                seen.insert(t["key"].as_str().unwrap().to_string());
            }
            if let Some(t) = l.get("record").and_then(|r| r["thread"].as_str()) {
                assert!(
                    seen.contains(t),
                    "record {} before its thread",
                    l["record"]["key"]
                );
            }
        }
    }
}

/// Runs the adapter once; stdin stays open until it ends, since closing it
/// asks the adapter to stop.
fn run(input: Value) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-claude-code-sessions"))
        .arg("collect")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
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
    assert!(child.wait().unwrap().success(), "collect failed: {out}");
    drop(stdin);
    let lines = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    Run { lines }
}

fn collect(dir: &Path, cursor: Option<&str>) -> Run {
    run(json!({"config": {"folder": dir}, "cursor": cursor, "follow": false}))
}

/// The keys of every step of one record, each with its threads first.
fn stepped(dir: &Path) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..1000 {
        let r =
            run(json!({"config": {"folder": dir}, "cursor": cursor, "limit": 1, "follow": false}));
        assert!(r.records().len() <= 1);
        r.assert_threads_first();
        keys.extend(r.keys());
        if r.lines.last().unwrap()["more"] == false {
            return keys;
        }
        cursor = Some(r.cursor());
    }
    panic!("too many steps");
}

#[test]
fn side_chats_are_children_of_the_session_they_replay() {
    let dir = fixtures("children", true);
    let run = collect(&dir, None);
    run.assert_threads_first();
    for t in run.threads() {
        let key = t["key"].as_str().unwrap();
        if key == S4 || key == S5 {
            assert_eq!(
                t["parent"], S1,
                "{key} is a child of the session it replays"
            );
            assert_eq!(t["place"], "/work/beta");
            assert_eq!(t["started_by"], "person");
        }
    }
    // Opened after the last replayed line with a time, or at its first own
    // line with one; never left to the upload time.
    let s4 = run.thread(S4);
    assert_eq!(
        (s4["title"].as_str(), s4["started_at"].as_str()),
        (Some("Side chat"), Some("2026-01-03T08:00:05.000Z"))
    );
    let s5 = run.thread(S5);
    assert_eq!(
        (s5["title"].as_str(), s5["started_at"].as_str()),
        (Some("Side notes"), Some("2026-01-03T08:10:00.000Z"))
    );
    // Its own records are its titles, each with a time; the replayed lines
    // are written once, from S1's own file.
    for r in run.records() {
        let thread = r["thread"].as_str().unwrap();
        if thread == S4 || thread == S5 {
            assert_eq!(r["kind"], "event", "{} belongs to S1", r["key"]);
            assert!(r["occurred_at"].is_string(), "{} has a time", r["key"]);
        }
    }
    for k in ["k01", "k04", "k05"] {
        assert_eq!(
            run.records().iter().filter(|r| r["key"] == k).count(),
            1,
            "{k}"
        );
    }
    // A later rename writes the thread again as a child.
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open(main_file(&dir, S4))
        .unwrap();
    let rename =
        json!({"type": "custom-title", "sessionId": S4, "customTitle": "Renamed side chat"});
    writeln!(f, "{rename}").unwrap();
    let renamed = collect(&dir, Some(&run.cursor()));
    renamed.assert_threads_first();
    let again = renamed.thread(S4);
    assert_eq!(
        (
            again["title"].as_str(),
            again["parent"].as_str(),
            again["started_at"].as_str()
        ),
        (
            Some("Renamed side chat"),
            Some(S1),
            Some("2026-01-03T08:00:05.000Z")
        )
    );
    assert!(renamed.records().iter().all(|r| r["kind"] == "event"));
    // Without S1's own file, the side chats still name S1 as their parent.
    let gone = fixtures("gone", true);
    fs::remove_file(main_file(&gone, S1)).unwrap();
    let rest = collect(&gone, None);
    rest.assert_threads_first();
    assert_eq!(rest.thread(S4)["parent"], S1);
    assert_eq!(rest.thread(S5)["parent"], S1);
    // In steps of one record, the same records with their threads first.
    let steps = fixtures("steps", true);
    assert_eq!(stepped(&steps), collect(&steps, None).keys());
}

#[test]
fn a_used_side_chat_is_a_session_with_its_place() {
    // A side chat the person wrote in, after a replayed start longer than
    // the search for a thread's first lines reads.
    const S6: &str = "aaaaaaaa-0000-4000-8000-000000000006";
    let dir = fixtures("used", false);
    let s1 = fs::read_to_string(main_file(&dir, S1)).unwrap();
    let mut text: String = s1
        .lines()
        .filter(|l| l.contains("\"uuid\":\"k0"))
        .map(|l| format!("{l}\n"))
        .collect();
    let filler = json!({"type": "api-request", "sessionId": S1, "body": "x".repeat(1 << 20)});
    for _ in 0..17 {
        text.push_str(&format!("{filler}\n"));
    }
    for line in [
        json!({"type": "custom-title", "sessionId": S6, "customTitle": "Side chat"}),
        json!({"type": "user", "uuid": "u1", "parentUuid": "k09", "sessionId": S6,
            "timestamp": "2026-01-03T09:00:00.000Z", "cwd": "/work/beta", "entrypoint": "cli",
            "origin": {"kind": "human"}, "message": {"role": "user", "content": "Is the endpoint tested?"}}),
        json!({"type": "assistant", "uuid": "u2", "parentUuid": "u1", "sessionId": S6,
            "timestamp": "2026-01-03T09:00:01.000Z", "cwd": "/work/beta",
            "message": {"content": [{"type": "text", "text": "Yes, by one test."}]}}),
    ] {
        text.push_str(&format!("{line}\n"));
    }
    fs::write(main_file(&dir, S6), text).unwrap();
    let run = collect(&dir, None);
    run.assert_threads_first();
    assert_eq!(run.record("u1").unwrap()["thread"], S6);
    let s6 = run.thread(S6);
    assert!(s6.get("parent").is_none(), "it has turns of its own");
    assert_eq!(
        (
            s6["place"].as_str(),
            s6["started_at"].as_str(),
            s6["title"].as_str()
        ),
        (
            Some("/work/beta"),
            Some("2026-01-03T09:00:00.000Z"),
            Some("Side chat")
        )
    );
}
