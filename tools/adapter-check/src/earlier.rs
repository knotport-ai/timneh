//! The checks from a cursor an earlier version of the adapter wrote.

use timneh_adapter_kit::validate::DeclaredKinds;

use crate::proc::{Close, call};
use crate::report::Report;
use crate::{Options, check_stderr, collect_input, read_collect};

/// Collects from a cursor an earlier version wrote, then from the cursor
/// that run returns, which must emit nothing new.
pub fn checks(
    o: &Options,
    r: &mut Report,
    kinds: &DeclaredKinds,
    earlier: &str,
) -> Result<(), String> {
    let label = "collect from an earlier version's cursor";
    let out = call(
        &o.adapter,
        "collect",
        Some(&collect_input(&o.config, Some(earlier), None, false)),
        Close::AtExit,
        o.timeout,
    )?;
    let run = read_collect(r, label, &out, kinds);
    check_stderr(r, label, &out, &run);
    r.info(&format!(
        "{label}: {} threads given their project alone, {} thread lines, {} records",
        run.project_only, run.thread_lines, run.count
    ));
    let Some(cursor) = run.cursor.clone() else {
        return Ok(());
    };
    let label = "collect from the cursor after the earlier one";
    let out = call(
        &o.adapter,
        "collect",
        Some(&collect_input(&o.config, Some(&cursor), None, false)),
        Close::AtExit,
        o.timeout,
    )?;
    let next = read_collect(r, label, &out, kinds);
    let again = next
        .records
        .keys()
        .filter(|k| run.records.contains_key(*k))
        .count();
    r.check(
        &format!("{label}: emits nothing new"),
        again == 0 && next.project_only == 0,
        || {
            format!(
                "{again} records emitted again, {} threads given their project again",
                next.project_only
            )
        },
    );
    Ok(())
}
