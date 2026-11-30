//! Adapters that read one or several folders of files: the `folder` and
//! `folders` settings, and a cursor that keeps a [`FileCursor`] for each
//! folder.
//!
//! The cursor is `{"m": 1, "f": {"<folder id>": <file cursor>}}`, where a
//! folder's id is a short hash of its path as the settings give it. A
//! folder no longer in the settings loses its positions; a new one starts
//! from nothing.
//!
//! A cursor of the format before this one, a bare [`FileCursor`] written
//! before threads named their project, is read as the cursor of the first
//! folder, and [`FolderCursors::earlier`] says so: the adapter then writes
//! the project of every thread that cursor covers before it goes on. The
//! next cursor it writes is of this format, which records that this was
//! done.
//!
//! A source that started with `since` keeps that time in the cursor as
//! `"s"` (milliseconds since the epoch): [`FolderCursors::since`].

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::filecursor::FileCursor;
use crate::since::Since;

/// The cursor format of [`FolderCursors`].
const FORMAT: u64 = 1;

fn home() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    #[cfg(windows)]
    let home = home.or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()));
    home.map(PathBuf::from)
}

fn expand(f: &str) -> Result<PathBuf, String> {
    if f.is_empty() {
        return Err("a folder is empty".into());
    }
    Ok(match f.strip_prefix("~/") {
        Some(rest) => home().ok_or("no home folder")?.join(rest),
        None => PathBuf::from(f),
    })
}

/// The folders the settings `v` name: `folder` (one path) or `folders` (a
/// list of paths), not both; `~/` stands for the home folder. Neither
/// gives `default_in_home` in the home folder.
pub fn from_settings(v: &Value, default_in_home: &str) -> Result<Vec<PathBuf>, String> {
    let one = v.get("folder").filter(|x| !x.is_null());
    let many = v.get("folders").filter(|x| !x.is_null());
    match (one, many) {
        (Some(_), Some(_)) => Err("give `folder` or `folders`, not both".into()),
        (Some(Value::String(f)), None) => Ok(vec![expand(f)?]),
        (Some(_), None) => Err("`folder` must be a string".into()),
        (None, Some(Value::Array(a))) => {
            if a.is_empty() {
                return Err("`folders` is empty".into());
            }
            let mut out: Vec<PathBuf> = Vec::new();
            for x in a {
                let f = x.as_str().ok_or("`folders` must be a list of strings")?;
                let p = expand(f)?;
                if out.contains(&p) {
                    return Err("a folder is given twice in `folders`".into());
                }
                out.push(p);
            }
            Ok(out)
        }
        (None, Some(_)) => Err("`folders` must be a list of strings".into()),
        (None, None) => Ok(vec![
            home()
                .ok_or("no home folder; set `folder` or `folders`")?
                .join(default_in_home),
        ]),
    }
}

/// The settings schema of `folder` and `folders`, to merge into an
/// adapter's own.
pub fn settings_schema(what: &str) -> Value {
    json!({
        "folder": {"type": "string", "description": format!("{what} Not together with `folders`.")},
        "folders": {"type": "array", "items": {"type": "string"}, "minItems": 1, "uniqueItems": true,
                    "description": "Several such folders, each read in turn, for example a container's shared folder beside this machine's own. Not together with `folder`."}
    })
}

/// One [`FileCursor`] per folder.
#[derive(Debug, Default)]
pub struct FolderCursors {
    /// In the order of the folders given to [`FolderCursors::decode`].
    pub cursors: Vec<FileCursor>,
    /// True when the input cursor was of the format before projects.
    pub earlier: bool,
    /// The time the source started from, when it started with `since`.
    /// Kept in the cursor, so that a run that stops part way, and every
    /// run after it, leave out what the first one left out. Set it with
    /// [`FolderCursors::start`].
    pub since: Option<Since>,
    ids: Vec<String>,
}

impl FolderCursors {
    /// The id of a folder in the cursor.
    pub fn id(folder: &std::path::Path) -> String {
        FileCursor::id(&folder.to_string_lossy())
    }

    /// Reads a cursor written by [`FolderCursors::encode`] or, of the
    /// earlier format, by [`FileCursor::encode`]; or none.
    pub fn decode(cursor: Option<&str>, folders: &[PathBuf]) -> Result<Self, String> {
        let ids: Vec<String> = folders.iter().map(|f| Self::id(f)).collect();
        let mut c = FolderCursors {
            cursors: folders.iter().map(|_| FileCursor::default()).collect(),
            earlier: false,
            since: None,
            ids,
        };
        let Some(text) = cursor.filter(|t| !t.is_empty()) else {
            return Ok(c);
        };
        let v: Value =
            serde_json::from_str(text).map_err(|_| "the cursor is not JSON".to_string())?;
        match v.get("m") {
            Some(m) => {
                if m.as_u64() != Some(FORMAT) {
                    return Err("the cursor has an unknown version".into());
                }
                let f = v
                    .get("f")
                    .and_then(Value::as_object)
                    .ok_or("the cursor has no folders")?;
                for (i, id) in c.ids.iter().enumerate() {
                    if let Some(fc) = f.get(id) {
                        c.cursors[i] = FileCursor::decode(Some(&fc.to_string()))?;
                    }
                }
                c.since = match v.get("s") {
                    None | Some(Value::Null) => None,
                    Some(s) => Some(Since::from_ms(
                        s.as_i64().ok_or("the cursor's start time is damaged")?,
                    )),
                };
            }
            None => {
                // The earlier format: the cursor of the only folder there was.
                let first = FileCursor::decode(Some(text))?;
                if let Some(slot) = c.cursors.first_mut() {
                    *slot = first;
                }
                c.earlier = true;
            }
        }
        Ok(c)
    }

    /// Takes the `since` of a fresh call (see [`crate::Collect::since`])
    /// unless the cursor already holds one, and returns the one that
    /// applies.
    pub fn start(&mut self, call_since: Option<Since>) -> Option<Since> {
        self.since = self.since.or(call_since);
        self.since
    }

    /// The cursor string, at most `max_chars` long: each folder gets an
    /// equal share.
    pub fn encode(&mut self, max_chars: usize) -> Result<String, String> {
        let n = self.cursors.len().max(1);
        let share = max_chars.saturating_sub(16 + 16 * n) / n;
        let mut f = Map::new();
        for (id, fc) in self.ids.iter().zip(self.cursors.iter_mut()) {
            let text = fc.encode(share)?;
            let v: Value =
                serde_json::from_str(&text).map_err(|_| "a folder cursor is not JSON")?;
            f.insert(id.clone(), v);
        }
        let mut v = json!({"m": FORMAT, "f": f});
        if let Some(s) = self.since {
            v["s"] = json!(s.ms());
        }
        Ok(v.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filecursor::{FileKey, FileState, Plan};

    #[test]
    fn settings() {
        let one = from_settings(&json!({"folder": "/a"}), ".x").unwrap();
        assert_eq!(one, vec![PathBuf::from("/a")]);
        let two = from_settings(&json!({"folders": ["/a", "/b"]}), ".x").unwrap();
        assert_eq!(two, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        for bad in [
            json!({"folder": "/a", "folders": ["/b"]}),
            json!({"folders": []}),
            json!({"folders": ["/a", "/a"]}),
            json!({"folders": "/a"}),
            json!({"folders": [1]}),
            json!({"folder": 1}),
            json!({"folder": ""}),
        ] {
            assert!(from_settings(&bad, ".x").is_err(), "{bad}");
        }
        // Null counts as not given.
        assert!(from_settings(&json!({"folder": null, "folders": ["/a"]}), ".x").is_ok());
    }

    fn one_file(offset: u64) -> FileCursor {
        let mut c = FileCursor::default();
        let k = FileKey::new("f", 1, 1);
        c.begin_run(std::slice::from_ref(&k), 10_000);
        c.keep(
            &k.id,
            FileState {
                offset,
                tail: "t".into(),
                complete: false,
                extra: Value::Null,
            },
        );
        c
    }

    #[test]
    fn positions_per_folder() {
        let folders = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let mut c = FolderCursors::decode(None, &folders).unwrap();
        assert!(!c.earlier);
        c.cursors[1] = one_file(7);
        let text = c.encode(10_000).unwrap();
        // The order of the folders does not matter; a new one starts empty.
        let other = vec![
            PathBuf::from("/c"),
            PathBuf::from("/b"),
            PathBuf::from("/a"),
        ];
        let d = FolderCursors::decode(Some(&text), &other).unwrap();
        assert!(!d.earlier);
        let id = FileCursor::id("f");
        assert_eq!(d.cursors[0].plan(&id), Plan::Start);
        assert!(matches!(d.cursors[1].plan(&id), Plan::Continue(s) if s.offset == 7));
        assert_eq!(d.cursors[2].plan(&id), Plan::Start);
    }

    #[test]
    fn an_earlier_cursor_is_the_first_folders() {
        let earlier = one_file(5).encode(10_000).unwrap();
        let folders = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let mut c = FolderCursors::decode(Some(&earlier), &folders).unwrap();
        assert!(c.earlier);
        let id = FileCursor::id("f");
        assert!(matches!(c.cursors[0].plan(&id), Plan::Continue(s) if s.offset == 5));
        assert_eq!(c.cursors[1].plan(&id), Plan::Start);
        // Written again, it is of the new format and no longer earlier.
        let text = c.encode(10_000).unwrap();
        let d = FolderCursors::decode(Some(&text), &folders).unwrap();
        assert!(!d.earlier);
        assert!(matches!(d.cursors[0].plan(&id), Plan::Continue(s) if s.offset == 5));
    }

    #[test]
    fn the_start_time_is_kept() {
        let folders = vec![PathBuf::from("/a")];
        let mut c = FolderCursors::decode(None, &folders).unwrap();
        let s = Since::parse("2026-01-02T10:00:00Z");
        assert_eq!(c.start(s), s);
        let text = c.encode(10_000).unwrap();
        let mut d = FolderCursors::decode(Some(&text), &folders).unwrap();
        assert_eq!(d.since, s);
        // A later call gives none; the cursor's stays.
        assert_eq!(d.start(None), s);
        let mut e = FolderCursors::decode(None, &folders).unwrap();
        assert_eq!(e.start(None), None);
        let v: Value = serde_json::from_str(&e.encode(10_000).unwrap()).unwrap();
        assert!(v.get("s").is_none());
        assert!(FolderCursors::decode(Some(r#"{"m":1,"f":{},"s":"x"}"#), &folders).is_err());
    }

    #[test]
    fn damage_and_room() {
        let folders = vec![PathBuf::from("/a")];
        assert!(FolderCursors::decode(Some("nope"), &folders).is_err());
        assert!(FolderCursors::decode(Some(r#"{"m":9,"f":{}}"#), &folders).is_err());
        assert!(FolderCursors::decode(Some(r#"{"m":1}"#), &folders).is_err());
        assert!(FolderCursors::decode(Some(""), &folders).is_ok());
        let mut c = FolderCursors::decode(None, &folders).unwrap();
        assert!(c.encode(100).unwrap().len() < 100);
    }
}
