//! The checks of `since`, for an adapter whose manifest says it.

use timneh_adapter_kit::validate::DeclaredKinds;
use timneh_adapter_kit::{Value, json, time};

use crate::proc::{Close, call};
use crate::report::Report;
use crate::{Options, Run, check_stderr, read_collect};

/// A fresh `collect` with `since`.
fn since_input(config: &Value, since: i64) -> Value {
    json!({"config": config, "cursor": null, "limit": null, "follow": false,
           "since": time::rfc3339_ms(since)})
}

/// For an adapter whose manifest says `since`: a fresh call with `since`
/// after every item of the first run emits no record, and one with `since`
/// in the middle of them emits exactly the records at or after it (records
/// without a time are not counted either way).
pub fn checks(
    o: &Options,
    r: &mut Report,
    kinds: &DeclaredKinds,
    run1: &Run,
) -> Result<(), String> {
    let mut times: Vec<i64> = run1.times.values().flatten().copied().collect();
    times.sort();
    times.dedup();
    let (Some(&last), Some(&middle)) = (times.last(), times.get(times.len() / 2)) else {
        r.info("since: the first run emitted no record with a time; not checked");
        return Ok(());
    };
    let label = "collect with since after every item";
    let out = call(
        &o.adapter,
        "collect",
        Some(&since_input(&o.config, last + 1)),
        Close::AtExit,
        o.timeout,
    )?;
    let after = read_collect(r, label, &out, kinds);
    r.check(
        &format!("{label}: emits no record"),
        after.count == 0,
        || format!("{} records", after.count),
    );
    r.info(&format!(
        "{label}: {} thread lines (changes to a thread given after since)",
        after.thread_lines
    ));
    let label = "collect with since in the middle";
    let out = call(
        &o.adapter,
        "collect",
        Some(&since_input(&o.config, middle)),
        Close::AtExit,
        o.timeout,
    )?;
    let mid = read_collect(r, label, &out, kinds);
    check_stderr(r, label, &out, &mid);
    let older = mid
        .times
        .values()
        .filter(|t| t.is_some_and(|t| t < middle))
        .count();
    let unknown = mid
        .times
        .keys()
        .filter(|k| !run1.records.contains_key(*k))
        .count();
    let missing = run1
        .times
        .iter()
        .filter(|(k, t)| t.is_some_and(|t| t >= middle) && !mid.records.contains_key(*k))
        .count();
    r.check(
        &format!("{label}: emits exactly the newer records"),
        older == 0 && unknown == 0 && missing == 0,
        || {
            format!(
                "{older} records older than since, {unknown} records the first run did not emit, {missing} newer records missing"
            )
        },
    );
    r.info(&format!(
        "since: {} of {} records at or after the middle time",
        mid.records.len(),
        run1.records.len()
    ));
    Ok(())
}
