//! The check's output: one line per check, then a summary.

use std::collections::HashMap;
use std::process::ExitCode;

use crate::Run;
use crate::proc::Outcome;

pub struct Report {
    passed: u32,
    failed: u32,
    warnings: u32,
    /// Print failures only.
    pub quiet: bool,
}

impl Report {
    pub fn new() -> Self {
        Report {
            passed: 0,
            failed: 0,
            warnings: 0,
            quiet: false,
        }
    }

    /// One check. `why` explains a failure; it is only called on failure.
    pub fn check(&mut self, name: &str, ok: bool, why: impl FnOnce() -> String) {
        if ok {
            self.passed += 1;
            if !self.quiet {
                println!("ok    {name}");
            }
        } else {
            self.failed += 1;
            let w = why();
            if w.is_empty() {
                println!("FAIL  {name}");
            } else {
                println!("FAIL  {name}: {w}");
            }
        }
    }

    pub fn warn_if(&mut self, cond: bool, what: &str) {
        if cond {
            self.warnings += 1;
            println!("warn  {what}");
        }
    }

    pub fn info(&self, what: &str) {
        println!("      {what}");
    }

    pub fn timing(&self, label: &str, out: &Outcome, run: &Run) {
        println!(
            "      {label}: {} records ({} keys), {} thread lines ({} threads), {} bytes out, {} bytes on standard error, {:.2} s",
            run.count,
            run.records.len(),
            run.thread_lines,
            run.threads.len(),
            out.stdout_bytes,
            out.stderr.len(),
            out.elapsed.as_secs_f64()
        );
        if let Some(c) = &run.cursor {
            println!(
                "      {label}: cursor {} characters, more: {}",
                c.chars().count(),
                run.more
            );
        }
    }

    pub fn stats(&self, by_kind: &HashMap<String, u64>, text_chars: u64, truncated: u64) {
        let mut kinds: Vec<_> = by_kind.iter().collect();
        kinds.sort();
        let list: Vec<String> = kinds.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!(
            "      records by kind: {}; text {text_chars} characters; {truncated} truncated",
            list.join(", ")
        );
    }

    pub fn finish(&self) -> ExitCode {
        println!(
            "{} passed, {} failed, {} warnings",
            self.passed, self.failed, self.warnings
        );
        if self.failed == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
