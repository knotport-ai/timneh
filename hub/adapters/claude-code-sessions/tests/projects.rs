//! Projects on threads, several folders, and the step from a cursor of the
//! format before projects, over copies of the synthetic fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use timneh_adapter_kit::{Value, json, serde_json};

const S1: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const S2: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const S3: &str = "aaaaaaaa-0000-4000-8000-000000000003";
const BETA: &str = "git.example.com/team/beta";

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

/// A copy of the Claude Code fixtures. With `repos`, beside the working folders
/// and their repositories, which the sessions point at.
fn fixtures(name: &str, repos: bool) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("claude-projects-{name}"));
    let _ = fs::remove_dir_all(&base);
    let work = base.join("work");
    if repos {
        copy_dir(&fixture("work"), &work, None);
    }
    let dir = base.join("claude");
    copy_dir(&fixture("claude"), &dir, repos.then_some(work.as_path()));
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
    let mut child = Command::new(env!("CARGO_BIN_EXE_timneh-adapter-claude-code-sessions"))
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

/// The threads of S1: the session, its subagent and its workflow agents.
fn s1_threads() -> Vec<String> {
    [S1.to_string()]
        .into_iter()
        .chain(["a1", "w1", "w2"].iter().map(|a| format!("{S1}/{a}")))
        .collect()
}

#[test]
fn threads_name_their_project() {
    let dir = fixtures("named", true);
    let run = collect(json!({"folder": dir}), None);
    assert!(run.ok);
    let p = run.projects();
    for t in s1_threads() {
        assert_eq!(p[&t].as_deref(), Some(BETA), "{t}");
    }
    // S2 is held in a worktree of the same repository, at another path.
    assert_eq!(p[S2].as_deref(), Some(BETA));
    // A working folder without a repository: no project.
    assert_eq!(p[S3], None);
    assert!(run.threads().iter().all(|t| t["started_by"].is_string()));
    // Working folders that are not on this machine give no project.
    let plain = collect(json!({"folder": fixtures("plain", false)}), None);
    assert!(plain.projects().values().all(Option::is_none));
}

#[test]
fn several_folders() {
    let one = fixtures("several-one", true);
    // A second folder with one session of its own.
    let two = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("claude-projects-several-two");
    let _ = fs::remove_dir_all(&two);
    let id = "bbbbbbbb-0000-4000-8000-000000000009";
    let proj = two.join("projects/-workspace-beta");
    fs::create_dir_all(&proj).unwrap();
    let line = json!({"type": "user", "uuid": "z01", "parentUuid": null, "sessionId": id,
        "timestamp": "2026-02-01T08:00:00.000Z", "cwd": "/workspace/beta",
        "message": {"role": "user", "content": "In the container."}});
    fs::write(proj.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();

    let config = json!({"folders": [one, two]});
    assert_eq!(check(config.clone())["ok"], true);
    let run = collect(config.clone(), None);
    assert!(run.ok);
    let p = run.projects();
    assert_eq!(p[S1].as_deref(), Some(BETA));
    // Its working folder is inside the container, not on this machine.
    assert_eq!(p[id], None);
    let keys: Vec<&str> = run
        .records()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert!(keys.contains(&"z01"));
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "every key once");
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["f"].as_object().unwrap().len(), 2);
    let again = collect(config.clone(), Some(&run.cursor()));
    assert!(again.records().is_empty() && again.threads().is_empty());
    // A folder that cannot be read now: the others are read, and its
    // positions are kept.
    let gone = two.with_file_name("claude-projects-several-gone");
    let _ = fs::remove_dir_all(&gone);
    fs::rename(&two, &gone).unwrap();
    assert_eq!(check(config.clone())["ok"], false);
    let without = collect(config.clone(), Some(&run.cursor()));
    assert!(without.ok && without.records().is_empty());
    fs::rename(&gone, &two).unwrap();
    let back = collect(config.clone(), Some(&without.cursor()));
    assert!(back.records().is_empty(), "nothing is read again");
    for bad in [
        json!({"folder": one, "folders": [two]}),
        json!({"folders": [two, two]}),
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
    let c: Value = serde_json::from_str(&run.cursor()).unwrap();
    assert_eq!(c["m"], 1);
    out
}

#[test]
fn a_cursor_from_the_version_before_projects() {
    // Made by the adapter before this change over these same fixtures.
    let earlier = fs::read_to_string(fixture("cursors/claude-code-sessions-earlier.txt")).unwrap();
    let earlier = earlier.trim();
    let dir = fixtures("earlier", false);
    let config = json!({"folder": dir});
    let run = collect(config.clone(), Some(earlier));
    // The working folders are not on this machine: no project to give, and
    // no record is sent again.
    assert!(assert_projects_only(&run).is_empty());
    let again = collect(config, Some(&run.cursor()));
    assert!(again.ok);
    assert!(again.records().is_empty() && again.threads().is_empty());
}

#[test]
fn an_earlier_cursor_gives_every_covered_thread_its_project() {
    let dir = fixtures("earlier-repos", true);
    let config = json!({"folder": dir});
    let first = collect(config.clone(), None);
    let c: Value = serde_json::from_str(&first.cursor()).unwrap();
    let earlier = c["f"].as_object().unwrap().values().next().unwrap();
    assert!(earlier.get("m").is_none() && earlier["v"] == 3);
    let run = collect(config.clone(), Some(&earlier.to_string()));
    let given = assert_projects_only(&run);
    let want: BTreeMap<String, String> = s1_threads()
        .into_iter()
        .chain([S2.to_string()])
        .map(|k| (k, BETA.to_string()))
        .collect();
    assert_eq!(given, want);
    let again = collect(config.clone(), Some(&run.cursor()));
    assert!(again.records().is_empty() && again.threads().is_empty());
    // Without children, the subagents' threads are not given one.
    let parents = json!({"folder": dir, "include_children": false});
    let first = collect(parents.clone(), None);
    let c: Value = serde_json::from_str(&first.cursor()).unwrap();
    let earlier = c["f"].as_object().unwrap().values().next().unwrap();
    let run = collect(parents, Some(&earlier.to_string()));
    let keys: Vec<String> = assert_projects_only(&run).into_keys().collect();
    assert_eq!(keys, vec![S1.to_string(), S2.to_string()]);
}
