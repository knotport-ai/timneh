//! Projects on threads, several folders, and the step from a cursor of the
//! format before projects or before name events, over copies of the
//! synthetic fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use timneh_adapter_kit::{Value, json, serde_json};

const A: &str = "00000001-0000-7000-8000-000000000001";
const B: &str = "00000002-0000-7000-8000-000000000002";
const F: &str = "00000004-0000-7000-8000-000000000004";
const C: &str = "00000005-0000-7000-8000-000000000005";
const L: &str = "00000006-0000-7000-8000-000000000006";
const ALPHA: &str = "git.example.com/team/alpha";

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(rel)
}

/// Copies a folder; files count as written now. `dot-git` becomes `.git`,
/// and with `work`, the working folders `/work/...` in session files become
/// the copy's `work/...`.
fn copy_dir(from: &Path, to: &Path, work: Option<&Path>) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name();
        let dest = to.join(if name == "dot-git" {
            ".git".into()
        } else {
            name
        });
        if p.is_dir() {
            copy_dir(&p, &dest, work);
            continue;
        }
        match work {
            Some(w) if p.extension().is_some_and(|x| x == "jsonl") => {
                let text = fs::read_to_string(&p).unwrap();
                let prefix = serde_json::to_string(&format!("{}/", w.display())).unwrap();
                let to_work = format!("\"cwd\":{}", prefix.trim_end_matches('"'));
                fs::write(&dest, text.replace("\"cwd\":\"/work/", &to_work)).unwrap();
            }
            _ => {
                fs::copy(&p, &dest).unwrap();
            }
        }
        fs::File::options()
            .write(true)
            .open(&dest)
            .unwrap()
            .set_modified(SystemTime::now())
            .unwrap();
    }
}

/// A copy of the Codex fixtures. With `repos`, beside the working folders
/// and their repositories, which the sessions point at.
fn fixtures(name: &str, repos: bool) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("codex-projects-{name}"));
    let _ = fs::remove_dir_all(&base);
    let work = base.join("work");
    if repos {
        copy_dir(&fixture("work"), &work, None);
    }
    let dir = base.join("codex");
    copy_dir(&fixture("codex"), &dir, repos.then_some(work.as_path()));
    dir
}

struct Run {
    ok: bool,
    lines: Vec<Value>,
}

impl Run {
    fn records(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("record")).collect()
    }
    fn threads(&self) -> Vec<&Value> {
        self.lines.iter().filter_map(|l| l.get("thread")).collect()
    }
    fn cursor(&self) -> String {
        self.lines
            .iter()
            .rev()
            .find_map(|l| l["cursor"].as_str())
            .unwrap()
            .to_string()
    }
    /// The project each thread was given, by key; every line of a thread
    /// gives the same one.
    fn projects(&self) -> BTreeMap<String, Option<String>> {
        let mut out: BTreeMap<String, Option<String>> = BTreeMap::new();
        for t in self.threads() {
            let key = t["key"].as_str().unwrap().to_string();
            let p = t["project"].as_str().map(str::to_string);
            if let Some(old) = out.insert(key.clone(), p.clone()) {
                assert_eq!(old, p, "thread {key} changed its project");
            }
        }
        out
    }
}

fn collect(config: Value, cursor: Option<&str>) -> Run {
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
        json!({"config": config, "cursor": cursor, "follow": false})
    )
    .unwrap();
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let ok = child.wait().unwrap().success();
    drop(stdin);
    let lines = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    Run { ok, lines }
}

fn check(config: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-codex-sessions"))
        .arg("check")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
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
    serde_json::from_str(out.trim()).unwrap()
}

#[test]
fn threads_name_their_project() {
    let dir = fixtures("named", true);
    let run = collect(json!({"folder": dir}), None);
    assert!(run.ok);
    let p = run.projects();
    // The origin remote of the working folder's repository, in the short
    // form there; the other remote is not used.
    assert_eq!(p[A].as_deref(), Some(ALPHA));
    assert_eq!(p[B].as_deref(), Some(ALPHA));
    // Held in a container at another path: the address the session
    // recorded itself gives the same project.
    assert_eq!(p[F].as_deref(), Some(ALPHA));
    // No repository, and two remotes without an origin: no project.
    assert_eq!(p[C], None);
    assert_eq!(p[L], None);
    assert!(run.threads().iter().all(|t| t["started_by"].is_string()));
    // Without the working folders, only the recorded address is known.
    let plain = collect(json!({"folder": fixtures("plain", false)}), None);
    let p = plain.projects();
    assert_eq!(p[A], None);
    assert_eq!(p[F].as_deref(), Some(ALPHA));
}

#[test]
fn several_folders() {
    let one = fixtures("several-one", true);
    // A second folder with one thread of its own.
    let two = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("codex-projects-several-two");
    let _ = fs::remove_dir_all(&two);
    let day = two.join("sessions/2026/02/01");
    fs::create_dir_all(&day).unwrap();
    let id = "00000008-0000-7000-8000-000000000008";
    let lines = [
        json!({"timestamp": "2026-02-01T08:00:00.000Z", "ordinal": 0, "type": "session_meta", "payload": {
            "id": id, "cwd": "/workspace/other", "originator": "codex-tui", "source": "cli",
            "thread_source": "user", "history_mode": "paginated",
            "git": {"repository_url": "ssh://git@git.example.com:2222/team/other.git"}}}),
        json!({"timestamp": "2026-02-01T08:00:01.000Z", "ordinal": 1, "type": "event_msg", "payload": {
            "type": "item_completed", "thread_id": id, "turn_id": "t", "item": {
                "type": "UserMessage", "id": "u", "content": [{"type": "text", "text": "In the container."}]}}}),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(
        day.join(format!("rollout-2026-02-01T08-00-00-{id}.jsonl")),
        text,
    )
    .unwrap();

    let config = json!({"folders": [one, two]});
    assert_eq!(check(config.clone())["ok"], true);
    let run = collect(config.clone(), None);
    assert!(run.ok);
    let p = run.projects();
    assert_eq!(p[A].as_deref(), Some(ALPHA));
    assert_eq!(p[id].as_deref(), Some("git.example.com/team/other"));
    let keys: Vec<&str> = run
        .records()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&format!("{id}:t:u").as_str()));
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "every key once");
    // The cursor keeps positions per folder; a second run emits nothing.
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["f"].as_object().unwrap().len(), 2);
    let again = collect(config.clone(), Some(&run.cursor()));
    assert!(again.records().is_empty() && again.threads().is_empty());
    // A folder that cannot be read now: the others are read, and its
    // positions are kept.
    let gone = two.with_file_name("codex-projects-several-gone");
    let _ = fs::remove_dir_all(&gone);
    fs::rename(&two, &gone).unwrap();
    assert_eq!(check(config.clone())["ok"], false);
    let without = collect(config.clone(), Some(&run.cursor()));
    assert!(without.ok && without.records().is_empty());
    fs::rename(&gone, &two).unwrap();
    let back = collect(config.clone(), Some(&without.cursor()));
    assert!(back.records().is_empty(), "nothing is read again");
    // `folder` and `folders` together, or an empty list, are refused.
    for bad in [
        json!({"folder": one, "folders": [two]}),
        json!({"folders": []}),
    ] {
        let r = collect(bad.clone(), None);
        assert!(!r.ok);
        assert_eq!(
            r.lines.last().unwrap()["error"]["code"],
            "invalid_config",
            "{bad}"
        );
        assert_eq!(check(bad)["ok"], false);
    }
}

/// The names a run from a cursor before name events gives again, by
/// thread: each with its thread line and its event, and nothing else.
fn names_given(run: &Run) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for r in run.records() {
        assert_eq!(
            (&r["kind"], &r["data"]["title"]),
            (&json!("event"), &json!("name"))
        );
        out.insert(
            r["thread"].as_str().unwrap().to_string(),
            r["text"].as_str().unwrap().to_string(),
        );
    }
    for t in run
        .threads()
        .into_iter()
        .filter(|t| t.get("title").is_some())
    {
        assert_eq!(
            out.get(t["key"].as_str().unwrap()),
            t["title"].as_str().map(String::from).as_ref()
        );
    }
    out
}

/// What every earlier cursor gives again: the current names of A and C.
fn fixture_names() -> BTreeMap<String, String> {
    BTreeMap::from([
        (A.to_string(), "Parser rename and alias".to_string()),
        (C.to_string(), "Log summary".to_string()),
    ])
}

/// Thread lines of a run from an earlier cursor: each carries only `key`
/// and `project`, and the run sends no record.
fn assert_projects_only(run: &Run) -> BTreeMap<String, String> {
    assert!(run.ok);
    assert!(run.records().is_empty(), "no record is sent again");
    let mut out = BTreeMap::new();
    for t in run.threads() {
        let o = t.as_object().unwrap();
        assert_eq!(o.len(), 2, "only key and project");
        out.insert(
            t["key"].as_str().unwrap().to_string(),
            t["project"].as_str().unwrap().to_string(),
        );
    }
    // The cursor it ends with is of the new format.
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["m"], 1);
    out
}

#[test]
fn a_cursor_from_the_version_before_projects() {
    // Made by the adapter before this change over these same fixtures.
    let earlier = fs::read_to_string(fixture("cursors/codex-sessions-earlier.txt")).unwrap();
    let earlier = earlier.trim();
    let dir = fixtures("earlier", false);
    let config = json!({"folder": dir});
    let mut run = collect(config.clone(), Some(earlier));
    // The cursor is from before name events too: the names come again.
    assert_eq!(names_given(&run), fixture_names());
    run.lines
        .retain(|l| l.get("record").is_none() && l["thread"].get("title").is_none());
    let given = assert_projects_only(&run);
    // Only F's session recorded its repository; the other working folders
    // are not on this machine.
    assert_eq!(given, BTreeMap::from([(F.to_string(), ALPHA.to_string())]));
    let again = collect(config, Some(&run.cursor()));
    assert!(again.ok);
    assert!(again.records().is_empty() && again.threads().is_empty());
}

#[test]
fn an_earlier_cursor_gives_every_covered_thread_its_project() {
    let dir = fixtures("earlier-repos", true);
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None);
    // The same positions, written as the version before projects wrote
    // them: the one folder's file cursor alone.
    let c: Value = serde_json::from_str(&first.cursor()).unwrap();
    let earlier = c["f"].as_object().unwrap().values().next().unwrap();
    assert!(earlier.get("m").is_none() && earlier["v"] == 3);
    let run = collect(config.clone(), Some(&earlier.to_string()));
    let given = assert_projects_only(&run);
    // The reviewer is left out by the settings, C and L have no project.
    let want: BTreeMap<String, String> = [A, B, F]
        .iter()
        .map(|k| (k.to_string(), ALPHA.to_string()))
        .collect();
    assert_eq!(given, want);
    let again = collect(config, Some(&run.cursor()));
    assert!(again.records().is_empty() && again.threads().is_empty());
}

#[test]
fn a_cursor_from_before_name_events_gives_each_name_once() {
    let dir = fixtures("names-earlier", false);
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None);
    // The same positions, as the version before name events wrote them.
    let mut c: Value = serde_json::from_str(&first.cursor()).unwrap();
    for f in c["f"].as_object_mut().unwrap().values_mut() {
        assert!(f["x"].as_object_mut().unwrap().remove("t").is_some());
    }
    let run = collect(config.clone(), Some(&c.to_string()));
    assert_eq!(names_given(&run), fixture_names());
    let again = collect(config, Some(&run.cursor()));
    assert!(again.records().is_empty() && again.threads().is_empty());
}
