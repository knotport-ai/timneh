//! A kit for writing Timneh adapters.
//!
//! An adapter is a program that reads one kind of source and prints threads
//! and records as JSON lines. Implement [`Adapter`] and call [`run`] from
//! `main`; the kit parses the call, reads the input, writes and checks each
//! line, enforces the contract's limits and handles the stop signal (the
//! collector closing standard input). See the README for a full example.
//!
//! Modules for adapters that read files: [`lines`] reads complete lines of
//! files that grow, [`filecursor`] keeps a compact cursor for a folder of
//! such files, [`folders`] reads the `folder` and `folders` settings and
//! keeps a cursor for each folder, [`since`] decides what a fresh source
//! with a start time leaves out, [`hash`] and [`time`] are small helpers,
//! and [`title`] names a thread from its first words.
//! [`project`] writes a repository address in its normal form and finds the
//! project of a working folder, with [`gitconfig`] reading the repository's
//! files. [`validate`] holds the contract checks that
//! `timneh-adapter-check` also uses.
//!
//! With the `sqlite` feature, [`sqlite`] reads a SQLite database that
//! another program owns and may be writing, and keeps a cursor of rows by
//! the time they last changed.

mod collect;
pub mod filecursor;
pub mod folders;
pub mod gitconfig;
pub mod hash;
pub mod lines;
pub mod project;
mod run;
pub mod since;
#[cfg(feature = "sqlite")]
pub mod sqlite;
pub mod time;
pub mod title;
mod types;
pub mod validate;
#[cfg(feature = "watch")]
pub mod watch;

pub use collect::{Collect, EmitError};
pub use project::{MAX_PROJECT_CHARS, Projects, normal_project};
pub use run::{Adapter, Error, ReadResult, STOP_GRACE, log, run};
pub use serde_json::{self, Value, json};
pub use since::Since;
pub use types::*;

/// The longest `text` of a record, in characters. Longer text is cut.
pub const MAX_TEXT_CHARS: usize = validate::MAX_TEXT_CHARS;
/// The longest `data` of a record, in characters of JSON.
pub const MAX_DATA_CHARS: usize = validate::MAX_DATA_CHARS;
/// The longest cursor, in characters.
pub const MAX_CURSOR_CHARS: usize = validate::MAX_CURSOR_CHARS;
