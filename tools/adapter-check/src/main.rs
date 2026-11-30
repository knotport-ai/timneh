//! `timneh-adapter-check`: runs an adapter and checks it against the
//! adapter contract. Prints one line per check and a summary of counts and
//! times; never prints content the adapter emitted.

mod earlier;
mod follow;
mod proc;
mod report;
mod since;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use timneh_adapter_kit::validate::{self, DeclaredKinds, LineKind};
use timneh_adapter_kit::{Value, hash, json, serde_json, time};

use proc::{Close, Outcome, call};
use report::Report;

const USAGE: &str = "usage: timneh-adapter-check <adapter> [options]

Runs the adapter's describe, check and collect calls and checks every line
against the adapter contract.

options:
  --config JSON        the adapter's settings (default {})
  --config-file PATH   read the settings from a file
  --timeout SECONDS    longest time one call may take (default 600)
  --no-paging          skip the runs in small steps from older cursors
  --step-limit N       the limit of each step of a stepped run; may be given
                       more than once (default: a quarter and a twentieth of
                       the records of one full run)
  --append-to FILE     a file of the source to append lines to; with it, the
                       check follows the adapter while it appends LINE ten
                       times, then half of it and the rest a moment later.
                       Each item and a cursor must arrive within two seconds,
                       and nothing while a line is half written. Run it on a
                       copy of the source: it changes the file.
  --append-line LINE   the line to append; `{n}` in it becomes the round's
                       number, so that each line is a new item
  --earlier-cursor FILE
                       a cursor an earlier version of the adapter wrote for
                       this source; the check collects from it, then again
                       from the cursor it returns, which must emit nothing
                       new
  --stats              print counts by kind and role";

struct Options {
    adapter: PathBuf,
    config: Value,
    timeout: Duration,
    paging: bool,
    step_limits: Vec<u64>,
    stats: bool,
    append: Option<(PathBuf, String)>,
    earlier: Option<String>,
}

fn options() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let mut o = Options {
        adapter: PathBuf::new(),
        config: json!({}),
        timeout: Duration::from_secs(600),
        paging: true,
        step_limits: Vec::new(),
        stats: false,
        append: None,
        earlier: None,
    };
    let mut adapter = None;
    let mut append_to = None;
    let mut append_line = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => {
                let v = args.next().ok_or("--config needs a value")?;
                o.config = serde_json::from_str(&v).map_err(|_| "--config is not JSON")?;
            }
            "--config-file" => {
                let p = args.next().ok_or("--config-file needs a path")?;
                let text = std::fs::read_to_string(&p).map_err(|_| "cannot read --config-file")?;
                o.config = serde_json::from_str(&text).map_err(|_| "--config-file is not JSON")?;
            }
            "--timeout" => {
                let s = args.next().ok_or("--timeout needs a value")?;
                o.timeout =
                    Duration::from_secs(s.parse().map_err(|_| "--timeout must be seconds")?);
            }
            "--no-paging" => o.paging = false,
            "--step-limit" => {
                let n = args.next().ok_or("--step-limit needs a number")?;
                let n: u64 = n
                    .parse()
                    .map_err(|_| "--step-limit must be a whole number")?;
                o.step_limits.push(n.max(1));
            }
            "--append-to" => {
                append_to = Some(PathBuf::from(
                    args.next().ok_or("--append-to needs a file")?,
                ))
            }
            "--append-line" => append_line = Some(args.next().ok_or("--append-line needs a line")?),
            "--stats" => o.stats = true,
            "--earlier-cursor" => {
                let p = args.next().ok_or("--earlier-cursor needs a file")?;
                let text =
                    std::fs::read_to_string(&p).map_err(|_| "cannot read --earlier-cursor")?;
                o.earlier = Some(text.trim().to_string());
            }
            "-h" | "--help" => return Err(USAGE.into()),
            _ if a.starts_with('-') => return Err(format!("unknown option {a}\n\n{USAGE}")),
            _ => adapter = Some(PathBuf::from(a)),
        }
    }
    o.append = match (append_to, append_line) {
        (Some(f), Some(l)) => Some((f, l)),
        (None, None) => None,
        _ => return Err("--append-to and --append-line go together".into()),
    };
    o.adapter = adapter.ok_or(USAGE)?;
    if let Some(word) = ["describe", "check", "collect", "read"]
        .iter()
        .find(|w| o.adapter.as_os_str() == **w)
    {
        return Err(format!(
            "timneh-adapter-check is not an adapter and has no `{word}` call; give it the path to an adapter program\n\n{USAGE}"
        ));
    }
    if !o.config.is_object() {
        return Err("the settings must be a JSON object".into());
    }
    Ok(o)
}

/// What one `collect` call emitted, reduced to what the checks need.
#[derive(Default)]
struct Run {
    /// Key to a hash of the record as emitted.
    records: HashMap<String, u64>,
    /// Key to when the record occurred, in milliseconds, when it says.
    times: HashMap<String, Option<i64>>,
    /// Records whose thread had no thread line with `started_by` before
    /// them in the same call.
    orphans: u64,
    /// Records in emitted order (duplicates included).
    count: u64,
    threads: HashSet<String>,
    thread_lines: u64,
    /// Threads given a project.
    projects: HashSet<String>,
    /// Thread lines of `key` and `project` alone.
    project_only: u64,
    cursor: Option<String>,
    more: bool,
    /// Text snippets used to look for content on standard error.
    snippets: Vec<String>,
    by_kind: HashMap<String, u64>,
    text_chars: u64,
    truncated: u64,
}

fn canonical_hash(v: &Value) -> u64 {
    hash::hash64(v.to_string().as_bytes())
}

/// Checks every line of a collect outcome and returns what it emitted.
fn read_collect(r: &mut Report, label: &str, out: &Outcome, kinds: &DeclaredKinds) -> Run {
    let mut run = Run::default();
    let mut problems: Vec<String> = Vec::new();
    let mut after_cursor = 0u64;
    let mut differing = 0u64;
    let mut error_line = None;
    // Threads given a thread line with `started_by` so far in this call.
    let mut announced: HashSet<String> = HashSet::new();
    for line in &out.lines {
        let v = match line {
            Ok(v) => v,
            Err(e) => {
                problems.push(e.clone());
                continue;
            }
        };
        let kind = match validate::line_kind(v) {
            Ok(k) => k,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        match kind {
            LineKind::Thread => {
                problems.extend(validate::thread(&v["thread"]));
                if let Some(k) = v["thread"]["key"].as_str() {
                    run.threads.insert(k.to_string());
                    if v["thread"]["started_by"].is_string() {
                        announced.insert(k.to_string());
                    }
                    if v["thread"]["project"].is_string() {
                        run.projects.insert(k.to_string());
                    }
                }
                if v["thread"].as_object().is_some_and(|t| {
                    t.contains_key("project") && t.keys().all(|k| k == "key" || k == "project")
                }) {
                    run.project_only += 1;
                }
                if let Some(t) = v["thread"]["title"].as_str() {
                    snippet(&mut run.snippets, t);
                }
                run.thread_lines += 1;
                after_cursor += 1;
            }
            LineKind::Record => {
                let rec = &v["record"];
                problems.extend(validate::record(rec, kinds));
                run.count += 1;
                after_cursor += 1;
                if let Some(t) = rec["thread"].as_str()
                    && !announced.contains(t)
                {
                    run.orphans += 1;
                }
                if let Some(k) = rec["key"].as_str() {
                    let at = rec["occurred_at"].as_str().and_then(time::parse_rfc3339_ms);
                    run.times.insert(k.to_string(), at);
                    let h = canonical_hash(rec);
                    if let Some(old) = run.records.insert(k.to_string(), h)
                        && old != h
                    {
                        differing += 1;
                    }
                }
                *run.by_kind
                    .entry(rec["kind"].as_str().unwrap_or("?").to_string())
                    .or_default() += 1;
                if let Some(t) = rec["text"].as_str() {
                    run.text_chars += t.chars().count() as u64;
                    snippet(&mut run.snippets, t);
                }
                if rec["truncated"] == json!(true) {
                    run.truncated += 1;
                }
            }
            LineKind::Cursor => {
                problems.extend(validate::cursor(v));
                run.cursor = v["cursor"].as_str().map(str::to_string);
                run.more = v["more"].as_bool().unwrap_or(false);
                after_cursor = 0;
            }
            LineKind::Error => {
                problems.extend(validate::error(v));
                error_line = Some(v["error"]["code"].as_str().unwrap_or("?").to_string());
            }
        }
    }
    problems.sort();
    problems.dedup();
    let ok_exit = out.status == Some(0);
    r.check(
        &format!("{label}: exits with status 0"),
        ok_exit,
        || match (&error_line, out.timed_out) {
            (_, true) => "timed out".into(),
            (Some(code), _) => format!("status {:?}, error {code}", out.status),
            (None, _) => format!("status {:?}", out.status),
        },
    );
    r.check(
        &format!("{label}: every line follows the contract"),
        problems.is_empty(),
        || {
            let shown: Vec<&str> = problems.iter().take(8).map(String::as_str).collect();
            format!("{} kinds of problem: {}", problems.len(), shown.join(" | "))
        },
    );
    r.check(
        &format!("{label}: output ends with a newline"),
        !out.unterminated,
        String::new,
    );
    r.check(
        &format!("{label}: every record's thread has its thread line earlier in the call"),
        run.orphans == 0,
        || {
            format!(
                "{} records name a thread with no thread line (with started_by) before them in this call; a node that never saw the thread refuses them",
                run.orphans
            )
        },
    );
    r.check(
        &format!("{label}: writes a cursor"),
        run.cursor.is_some(),
        String::new,
    );
    r.check(
        &format!("{label}: nothing after the last cursor"),
        after_cursor == 0 || !ok_exit,
        || format!("{after_cursor} lines after the last cursor would be dropped"),
    );
    r.warn_if(
        differing > 0,
        &format!("{label}: {differing} keys emitted twice with different content"),
    );
    run
}

fn snippet(list: &mut Vec<String>, text: &str) {
    let t = text.trim();
    if t.chars().count() >= 16 && list.len() < 20_000 {
        list.push(t.chars().take(32).collect());
    }
}

fn check_stderr(r: &mut Report, label: &str, out: &Outcome, run: &Run) {
    let err = String::from_utf8_lossy(&out.stderr);
    let leaked = run
        .snippets
        .iter()
        .filter(|s| err.contains(s.as_str()))
        .count();
    let json_lines = err
        .lines()
        .filter(|l| l.trim_start().starts_with("{\"record\""))
        .count();
    r.check(
        &format!("{label}: standard error carries no content"),
        leaked == 0 && json_lines == 0,
        || format!("{leaked} emitted texts and {json_lines} record lines found on standard error"),
    );
}

fn collect_input(config: &Value, cursor: Option<&str>, limit: Option<u64>, follow: bool) -> Value {
    json!({"config": config, "cursor": cursor, "limit": limit, "follow": follow})
}

fn main() -> ExitCode {
    let o = match options() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut r = Report::new();
    match checks(&o, &mut r) {
        Ok(()) => {}
        Err(e) => r.check("adapter can be run", false, || e.clone()),
    }
    r.finish()
}

fn checks(o: &Options, r: &mut Report) -> Result<(), String> {
    let t = o.timeout;
    // describe
    let d = call(&o.adapter, "describe", None, Close::AtExit, t)?;
    r.check("describe: exits with status 0", d.status == Some(0), || {
        format!("status {:?}", d.status)
    });
    let lines: Vec<&Value> = d.lines.iter().filter_map(|l| l.as_ref().ok()).collect();
    r.check(
        "describe: prints one JSON line",
        d.lines.len() == 1 && lines.len() == 1,
        || format!("{} lines", d.lines.len()),
    );
    let manifest = lines.first().cloned().cloned().unwrap_or(Value::Null);
    let problems = validate::manifest(&manifest);
    r.check(
        "describe: the manifest follows the contract",
        problems.is_empty(),
        || problems.join(" | "),
    );
    let name = manifest["name"].as_str().unwrap_or("");
    let file = o
        .adapter
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let expected = format!("{}{name}", validate::PROGRAM_PREFIX);
    r.check(
        &format!("describe: the program is named {expected}"),
        file == expected || file == format!("{expected}.exe"),
        || format!("the file is named {file}"),
    );
    let kinds = DeclaredKinds::from_manifest(&manifest);
    let follows = manifest["follow"].as_bool().unwrap_or(false);
    r.info(&format!(
        "adapter {} {}, kinds: {}",
        manifest["name"].as_str().unwrap_or("?"),
        manifest["version"].as_str().unwrap_or("?"),
        kinds
            .0
            .iter()
            .map(|(k, d)| if *d {
                format!("{k} (durable)")
            } else {
                k.clone()
            })
            .collect::<Vec<_>>()
            .join(", ")
    ));

    // check
    let c = call(
        &o.adapter,
        "check",
        Some(&json!({"config": o.config})),
        Close::AfterInput,
        t,
    )?;
    let line = c
        .lines
        .first()
        .and_then(|l| l.as_ref().ok())
        .cloned()
        .unwrap_or(Value::Null);
    let shape_ok = c.status == Some(0)
        && c.lines.len() == 1
        && line["ok"].is_boolean()
        && (line["ok"] == json!(true) || line["detail"].is_string());
    r.check("check: answers {\"ok\": ...}", shape_ok, || {
        format!("status {:?}", c.status)
    });
    if line["ok"] != json!(true) {
        r.check(
            "check: the source can be reached with these settings",
            false,
            || "the adapter answered ok: false".into(),
        );
        return Ok(());
    }

    // A bad input must end in an error line and a non-zero status.
    let bad = call(
        &o.adapter,
        "collect",
        Some(&json!({"config": 5})),
        Close::AtExit,
        t,
    )?;
    let last_is_error = bad
        .lines
        .last()
        .and_then(|l| l.as_ref().ok())
        .is_some_and(|v| v.get("error").is_some());
    r.check(
        "collect with bad input: fails with an error line",
        bad.status != Some(0) && last_is_error,
        || format!("status {:?}", bad.status),
    );

    // First full run.
    let first = call(
        &o.adapter,
        "collect",
        Some(&collect_input(&o.config, None, None, false)),
        Close::AtExit,
        t,
    )?;
    let run1 = read_collect(r, "collect from no cursor", &first, &kinds);
    check_stderr(r, "collect from no cursor", &first, &run1);
    r.warn_if(
        run1.more,
        "collect from no cursor: says more without a limit",
    );
    r.timing("first run", &first, &run1);
    r.info(&format!(
        "threads with a project: {} of {}",
        run1.projects.len(),
        run1.threads.len()
    ));
    if o.stats {
        r.stats(&run1.by_kind, run1.text_chars, run1.truncated);
    }
    let Some(cursor1) = run1.cursor.clone() else {
        return Ok(());
    };

    // Second run from the returned cursor emits nothing already emitted.
    let second = call(
        &o.adapter,
        "collect",
        Some(&collect_input(&o.config, Some(&cursor1), None, false)),
        Close::AtExit,
        t,
    )?;
    let run2 = read_collect(r, "collect from the returned cursor", &second, &kinds);
    let again = run2
        .records
        .keys()
        .filter(|k| run1.records.contains_key(*k))
        .count();
    r.check(
        "collect from the returned cursor: emits nothing already emitted",
        again == 0,
        || {
            format!(
                "{again} of {} records were emitted before",
                run2.records.len()
            )
        },
    );
    r.timing("second run", &second, &run2);
    if let Some(c2) = &run2.cursor {
        r.info(&format!(
            "cursor after the second run: {} characters",
            c2.chars().count()
        ));
    }

    if manifest["since"] == json!(true) {
        since::checks(o, r, &kinds, &run1)?;
    }

    // Small steps: each from the cursor the previous step returned. Together
    // they must give exactly the keys of the first run.
    if o.paging && !run1.records.is_empty() {
        let total = run1.records.len() as u64;
        let mut limits = if o.step_limits.is_empty() {
            vec![(total / 4).max(1), (total / 20).max(1)]
        } else {
            o.step_limits.clone()
        };
        limits.dedup();
        for limit in limits {
            stepped(o, r, &kinds, &run1, limit)?;
        }
    }

    // Stopping: close standard input while it runs.
    let stop = call(
        &o.adapter,
        "collect",
        Some(&collect_input(&o.config, None, None, follows)),
        Close::After(Duration::from_millis(300)),
        t.max(Duration::from_secs(10)),
    )?;
    let in_time = stop
        .stop_to_exit
        .is_none_or(|d| d <= Duration::from_secs(5));
    let run = read_collect(
        r,
        if follows {
            "collect, following, then stopped"
        } else {
            "collect, then stopped"
        },
        &stop,
        &kinds,
    );
    check_stderr(r, "collect, then stopped", &stop, &run);
    r.check(
        "stopping: exits within five seconds of standard input closing",
        in_time && !stop.timed_out,
        || match stop.stop_to_exit {
            Some(d) => format!("took {:.1} s", d.as_secs_f64()),
            None => "did not exit".into(),
        },
    );
    if let Some(d) = stop.stop_to_exit {
        r.info(&format!(
            "stopping: exited {:.2} s after standard input closed",
            d.as_secs_f64()
        ));
    }

    // Following: lines appended while the adapter runs.
    if let Some((file, line)) = &o.append {
        if !follows {
            r.warn_if(
                true,
                "--append-to given, but the manifest says the adapter cannot follow",
            );
        } else {
            let cursor = run2.cursor.clone().unwrap_or(cursor1.clone());
            follow_check(o, r, &kinds, &cursor, file, line)?;
        }
    }

    if let Some(earlier) = &o.earlier {
        earlier::checks(o, r, &kinds, earlier)?;
    }

    // read, for records stored as a path.
    let durable: Vec<&String> = kinds.0.iter().filter(|(_, d)| *d).map(|(k, _)| k).collect();
    if !durable.is_empty() {
        r.info("durable kinds are declared: test `read` with records that carry `at` by hand");
    }
    Ok(())
}

/// Collects from no cursor in steps of `limit` records, each from the
/// cursor the step before returned, and compares the keys and threads with
/// one unlimited run.
fn stepped(
    o: &Options,
    r: &mut Report,
    kinds: &DeclaredKinds,
    run1: &Run,
    limit: u64,
) -> Result<(), String> {
    const MAX_STEPS: u32 = 100_000;
    let mut keys: HashMap<String, u64> = HashMap::new();
    let mut threads: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;
    let mut steps = 0;
    let mut over_limit = false;
    let mut ok = true;
    let started = std::time::Instant::now();
    r.quiet = true;
    loop {
        steps += 1;
        let input = collect_input(&o.config, cursor.as_deref(), Some(limit), false);
        let out = call(
            &o.adapter,
            "collect",
            Some(&input),
            Close::AtExit,
            o.timeout,
        )?;
        let run = read_collect(
            r,
            &format!("collect step {steps} (limit {limit})"),
            &out,
            kinds,
        );
        over_limit |= run.count > limit;
        keys.extend(run.records);
        threads.extend(run.threads);
        if out.status != Some(0) || run.cursor.is_none() {
            ok = false;
            break;
        }
        cursor = run.cursor;
        if !run.more || steps >= MAX_STEPS {
            break;
        }
    }
    r.quiet = false;
    let label = format!("collect in steps of {limit}");
    r.check(
        &format!("{label}: no step emits more than the limit"),
        !over_limit,
        String::new,
    );
    let missing = run1
        .records
        .keys()
        .filter(|k| !keys.contains_key(*k))
        .count();
    let extra = keys
        .keys()
        .filter(|k| !run1.records.contains_key(*k))
        .count();
    let lost_threads = run1
        .threads
        .iter()
        .filter(|t| !threads.contains(*t))
        .count();
    let changed = keys
        .iter()
        .filter(|(k, h)| run1.records.get(*k).is_some_and(|h1| h1 != *h))
        .count();
    r.check(&format!("{label}: the same keys and threads as one run"), ok && missing == 0 && extra == 0 && lost_threads == 0, || {
        let hint = if missing == 0 && lost_threads == 0 { " (a source that grew during the check also gives new keys)" } else { "" };
        format!("{steps} steps; {missing} keys missing, {extra} keys new, {lost_threads} threads missing{hint}")
    });
    r.warn_if(
        changed > 0,
        &format!("{label}: {changed} records differ from the first run under the same key"),
    );
    r.info(&format!(
        "{label}: {steps} steps, {} keys and {} threads, {:.1} s",
        keys.len(),
        threads.len(),
        started.elapsed().as_secs_f64()
    ));
    Ok(())
}

/// Follows the adapter while lines are appended to the source.
fn follow_check(
    o: &Options,
    r: &mut Report,
    kinds: &DeclaredKinds,
    cursor: &str,
    file: &std::path::Path,
    line: &str,
) -> Result<(), String> {
    const ROUNDS: u32 = 10;
    let input = collect_input(&o.config, Some(cursor), None, true);
    let f = follow::run(&o.adapter, &input, file, line, ROUNDS)?;
    let out = Outcome {
        status: if f.stop.is_some() { Some(0) } else { None },
        lines: f.lines,
        stdout_bytes: 0,
        stderr: f.stderr,
        elapsed: Duration::ZERO,
        stop_to_exit: f.stop,
        timed_out: f.stop.is_none(),
        unterminated: false,
    };
    let run = read_collect(
        r,
        "collect, following while lines are appended",
        &out,
        kinds,
    );
    check_stderr(r, "collect, following while lines are appended", &out, &run);
    let late: Vec<String> = f
        .delays
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_none_or(|d| d > follow::LIMIT))
        .map(|(i, d)| match d {
            Some(d) => format!("line {} took {:.2} s", i + 1, d.as_secs_f64()),
            None => format!("line {} did not arrive", i + 1),
        })
        .collect();
    r.check(
        "following: each appended item and a cursor within two seconds",
        late.is_empty(),
        || late.join(", "),
    );
    r.check(
        "following: nothing is emitted for a half-written line",
        f.early == 0,
        || format!("{} records arrived before the line was complete", f.early),
    );
    r.check(
        "following: the completed line and a cursor within two seconds",
        f.completed.is_some_and(|d| d <= follow::LIMIT),
        || match f.completed {
            Some(d) => format!("took {:.2} s", d.as_secs_f64()),
            None => "it did not arrive".into(),
        },
    );
    r.check(
        "following: exits within five seconds of standard input closing",
        f.stop.is_some_and(|d| d <= Duration::from_secs(5)),
        || "it did not exit in time".into(),
    );
    let mut all: Vec<Duration> = f
        .delays
        .iter()
        .flatten()
        .copied()
        .chain(f.completed)
        .collect();
    all.sort();
    if let (Some(first), Some(last)) = (all.first(), all.last()) {
        let median = all[all.len() / 2];
        r.info(&format!(
            "following: delay from append to record and cursor over {} lines: median {:.0} ms, fastest {:.0} ms, slowest {:.0} ms",
            all.len(),
            median.as_secs_f64() * 1000.0,
            first.as_secs_f64() * 1000.0,
            last.as_secs_f64() * 1000.0
        ));
    }
    Ok(())
}
