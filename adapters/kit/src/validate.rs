//! Checks of raw output lines against the adapter contract.
//!
//! These work on `serde_json::Value`, not on the kit's types, so that they
//! can judge the output of any adapter, written with this kit or not. Each
//! function returns a list of problems; an empty list means the object is
//! valid. A problem never quotes a value from the object.

use serde_json::{Map, Value};

use crate::project::{MAX_PROJECT_CHARS, normal_project};

pub const MAX_TEXT_CHARS: usize = 100_000;
pub const MAX_DATA_CHARS: usize = 16_000;
pub const MAX_CURSOR_CHARS: usize = 256_000;
pub const MAX_HANDLE_CHARS: usize = 200;

/// The prefix of every adapter program's file name.
pub const PROGRAM_PREFIX: &str = "timneh-adapter-";
/// Names an adapter cannot have: `timneh-adapter-check` and
/// `timneh-adapter-kit` are the check program and the library.
pub const RESERVED_NAMES: &[&str] = &["check", "kit"];

pub const KINDS: &[&str] = &[
    "message", "document", "event", "activity", "sample", "media", "location",
];
pub const ROLES: &[&str] = &["person", "agent", "peer", "tool", "system"];
pub const STARTED_BY: &[&str] = &["person", "agent", "system"];
pub const SENSITIVITY: &[&str] = &["normal", "sensitive", "third_party"];

/// What kind of line an output line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Thread,
    Record,
    Cursor,
    Error,
}

/// The kinds a manifest declares, with whether each is durable.
#[derive(Debug, Clone, Default)]
pub struct DeclaredKinds(pub Vec<(String, bool)>);

impl DeclaredKinds {
    pub fn from_manifest(manifest: &Value) -> Self {
        let mut out = Vec::new();
        if let Some(kinds) = manifest.get("kinds").and_then(Value::as_array) {
            for k in kinds {
                if let Some(name) = k.get("kind").and_then(Value::as_str) {
                    let durable = k.get("durable").and_then(Value::as_bool).unwrap_or(false);
                    out.push((name.to_string(), durable));
                }
            }
        }
        DeclaredKinds(out)
    }

    fn durable(&self, kind: &str) -> Option<bool> {
        self.0.iter().find(|(k, _)| k == kind).map(|(_, d)| *d)
    }
}

/// Number of characters (Unicode scalar values) in `s`.
pub fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Length of `v` written as compact JSON, in characters.
pub fn json_chars(v: &Value) -> usize {
    chars(&serde_json::to_string(v).unwrap_or_default())
}

/// True for an RFC 3339 date and time such as `2026-01-02T03:04:05.678Z`.
pub fn is_rfc3339(s: &str) -> bool {
    let b = s.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let digits = |r: std::ops::Range<usize>| r.into_iter().all(digit);
    if b.len() < 20
        || !digits(0..4)
        || b[4] != b'-'
        || !digits(5..7)
        || b[7] != b'-'
        || !digits(8..10)
        || !matches!(b[10], b'T' | b't' | b' ')
        || !digits(11..13)
        || b[13] != b':'
        || !digits(14..16)
        || b[16] != b':'
        || !digits(17..19)
    {
        return false;
    }
    let mut i = 19;
    if b[i] == b'.' {
        i += 1;
        let start = i;
        while digit(i) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    match b.get(i) {
        Some(b'Z') | Some(b'z') => i + 1 == b.len(),
        Some(b'+') | Some(b'-') => {
            i + 6 == b.len() && digits(i + 1..i + 3) && b[i + 3] == b':' && digits(i + 4..i + 6)
        }
        _ => false,
    }
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

struct Problems<'a> {
    what: &'a str,
    list: Vec<String>,
}

impl Problems<'_> {
    fn add(&mut self, msg: impl AsRef<str>) {
        self.list.push(format!("{}: {}", self.what, msg.as_ref()));
    }

    fn unknown(&mut self, obj: &Map<String, Value>, known: &[&str]) {
        for k in obj.keys() {
            if !known.contains(&k.as_str()) {
                self.add(format!("unknown field `{k}`"));
            }
        }
    }

    fn string(&mut self, obj: &Map<String, Value>, field: &str, required: bool) -> Option<String> {
        match obj.get(field) {
            None | Some(Value::Null) if !required => None,
            None | Some(Value::Null) => {
                self.add(format!("`{field}` is missing"));
                None
            }
            Some(Value::String(s)) if required && s.is_empty() => {
                self.add(format!("`{field}` is empty"));
                None
            }
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                self.add(format!("`{field}` is not a string"));
                None
            }
        }
    }

    fn one_of(&mut self, obj: &Map<String, Value>, field: &str, allowed: &[&str], required: bool) {
        if let Some(s) = self.string(obj, field, required)
            && !allowed.contains(&s.as_str())
        {
            self.add(format!("`{field}` is not one of {}", allowed.join(", ")));
        }
    }

    fn time(&mut self, obj: &Map<String, Value>, field: &str) {
        if let Some(s) = self.string(obj, field, false)
            && !is_rfc3339(&s)
        {
            self.add(format!("`{field}` is not an RFC 3339 time"));
        }
    }

    fn boolean(&mut self, obj: &Map<String, Value>, field: &str) {
        if !obj.get(field).is_some_and(Value::is_boolean) {
            self.add(format!("`{field}` must be true or false"));
        }
    }
}

/// Problems with a manifest as `describe` printed it.
pub fn manifest(v: &Value) -> Vec<String> {
    let mut p = Problems {
        what: "manifest",
        list: Vec::new(),
    };
    let Some(m) = v.as_object() else {
        p.add("not an object");
        return p.list;
    };
    p.unknown(
        m,
        &[
            "protocol", "name", "version", "title", "reads", "runs_on", "needs", "kinds",
            "suggests", "config", "backfill", "follow", "since", "capture",
        ],
    );
    if m.get("protocol").and_then(Value::as_u64) != Some(1) {
        p.add("`protocol` must be 1");
    }
    if let Some(name) = p.string(m, "name", true)
        && !is_name(&name)
    {
        p.add("`name` must be lower case letters, digits and hyphens");
    }
    if let Some(name) = m.get("name").and_then(Value::as_str)
        && RESERVED_NAMES.contains(&name)
    {
        p.add(format!(
            "`name` cannot be `{name}`: timneh-adapter-{name} is not an adapter"
        ));
    }
    for f in ["version", "title", "reads"] {
        p.string(m, f, true);
    }
    p.one_of(m, "runs_on", &["device", "any"], true);
    if m.contains_key("capture") {
        p.one_of(m, "capture", &["host_history", "explicit_checkpoint"], true);
    }
    match m.get("needs").and_then(Value::as_object) {
        None => p.add("`needs` must be an object"),
        Some(n) => {
            p.unknown(n, &["paths", "hosts", "access"]);
            for f in ["paths", "hosts", "access"] {
                match n.get(f) {
                    None => {}
                    Some(Value::Array(a)) if a.iter().all(Value::is_string) => {}
                    Some(_) => p.add(format!("`needs.{f}` must be a list of strings")),
                }
            }
        }
    }
    match m.get("kinds").and_then(Value::as_array) {
        None => p.add("`kinds` must be a list"),
        Some(a) if a.is_empty() => p.add("`kinds` is empty"),
        Some(a) => {
            let mut seen = Vec::new();
            for k in a {
                let Some(k) = k.as_object() else {
                    p.add("an entry of `kinds` is not an object");
                    continue;
                };
                p.unknown(k, &["kind", "durable", "schema"]);
                p.one_of(k, "kind", KINDS, true);
                if let Some(name) = k.get("kind").and_then(Value::as_str) {
                    if seen.contains(&name) {
                        p.add(format!("kind `{name}` is declared twice"));
                    }
                    seen.push(name);
                }
                p.boolean(k, "durable");
                if let Some(s) = k.get("schema")
                    && !(s.is_object() || s.is_boolean() || s.is_null())
                {
                    p.add("a kind's `schema` must be a JSON Schema object");
                }
            }
        }
    }
    match m.get("suggests").and_then(Value::as_object) {
        None => p.add("`suggests` must be an object"),
        Some(s) => {
            p.unknown(s, &["profile", "sensitivity", "retention_days"]);
            p.string(s, "profile", false);
            p.one_of(s, "sensitivity", SENSITIVITY, false);
            if let Some(r) = s.get("retention_days")
                && !(r.is_null() || r.is_u64())
            {
                p.add("`suggests.retention_days` must be a whole number");
            }
        }
    }
    match m.get("config") {
        Some(Value::Object(_)) | Some(Value::Bool(_)) => {}
        _ => p.add("`config` must be a JSON Schema object"),
    }
    p.boolean(m, "backfill");
    p.boolean(m, "follow");
    // Optional: false when left out.
    if m.contains_key("since") {
        p.boolean(m, "since");
    }
    p.list
}

/// Tells what kind of line `v` is, or why it is none.
pub fn line_kind(v: &Value) -> Result<LineKind, String> {
    let Some(o) = v.as_object() else {
        return Err("line is not a JSON object".into());
    };
    let has = |k: &str| o.contains_key(k);
    let kind = if has("thread") {
        LineKind::Thread
    } else if has("record") {
        LineKind::Record
    } else if has("cursor") {
        LineKind::Cursor
    } else if has("error") {
        LineKind::Error
    } else {
        return Err("line is none of thread, record, cursor or error".into());
    };
    let allowed: &[&str] = match kind {
        LineKind::Cursor => &["cursor", "more"],
        LineKind::Thread => &["thread"],
        LineKind::Record => &["record"],
        LineKind::Error => &["error"],
    };
    if let Some(extra) = o.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("line has an unexpected field `{extra}`"));
    }
    Ok(kind)
}

/// Problems with the object inside a `thread` line.
pub fn thread(v: &Value) -> Vec<String> {
    let mut p = Problems {
        what: "thread",
        list: Vec::new(),
    };
    let Some(t) = v.as_object() else {
        p.add("not an object");
        return p.list;
    };
    p.unknown(
        t,
        &[
            "key",
            "title",
            "place",
            "client",
            "project",
            "started_by",
            "parent",
            "started_at",
        ],
    );
    p.string(t, "key", true);
    for f in ["title", "place", "client", "parent"] {
        p.string(t, f, false);
    }
    if let Some(project) = p.string(t, "project", false)
        && normal_project(&project).as_deref() != Some(project.as_str())
    {
        p.add(format!(
            "`project` is not a repository address in the normal form (host/path, lower case, at most {MAX_PROJECT_CHARS} characters)"
        ));
    }
    // `started_by` may be left out for a thread the node already holds,
    // which keeps its own; the node refuses a new thread without it. A line
    // of `key` and `project` alone sets the project of a thread held before.
    p.one_of(t, "started_by", STARTED_BY, false);
    p.time(t, "started_at");
    if t.get("parent").is_some() && t.get("parent") == t.get("key") {
        p.add("`parent` is the thread itself");
    }
    p.list
}

/// Problems with the object inside a `record` line.
pub fn record(v: &Value, kinds: &DeclaredKinds) -> Vec<String> {
    let mut p = Problems {
        what: "record",
        list: Vec::new(),
    };
    let Some(r) = v.as_object() else {
        p.add("not an object");
        return p.list;
    };
    p.unknown(
        r,
        &[
            "key",
            "thread",
            "seq",
            "kind",
            "role",
            "occurred_at",
            "ends_at",
            "text",
            "data",
            "at",
            "handle",
            "participants",
            "sensitivity",
            "replaces",
            "truncated",
        ],
    );
    p.string(r, "key", true);
    if p.string(r, "thread", false).is_some()
        && !r.get("seq").is_some_and(|s| s.is_i64() || s.is_u64())
    {
        p.add("a record in a thread needs `seq`");
    }
    p.string(r, "replaces", false);
    if let Some(s) = r.get("seq")
        && !(s.is_null() || s.is_i64() || s.is_u64())
    {
        p.add("`seq` must be a whole number");
    }
    p.one_of(r, "kind", KINDS, true);
    let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
    let durable = kinds.durable(kind);
    if KINDS.contains(&kind) && durable.is_none() {
        p.add(format!("kind `{kind}` is not declared in the manifest"));
    }
    match (kind, r.get("role")) {
        ("message", None | Some(Value::Null)) => p.add("a message needs `role`"),
        ("message", _) => p.one_of(r, "role", ROLES, true),
        (_, None | Some(Value::Null)) => {}
        (_, Some(_)) => p.add("`role` is only for messages"),
    }
    p.time(r, "occurred_at");
    p.time(r, "ends_at");
    if let Some(text) = p.string(r, "text", false)
        && chars(&text) > MAX_TEXT_CHARS
    {
        p.add(format!("`text` is longer than {MAX_TEXT_CHARS} characters"));
    }
    match r.get("truncated") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
        Some(Value::Bool(true)) if r.get("text").is_some_and(Value::is_string) => {}
        Some(Value::Bool(true)) => p.add("`truncated` is set but there is no `text`"),
        Some(_) => p.add("`truncated` must be true or false"),
    }
    if let Some(d) = r.get("data")
        && !d.is_null()
        && json_chars(d) > MAX_DATA_CHARS
    {
        p.add(format!(
            "`data` is longer than {MAX_DATA_CHARS} characters as JSON"
        ));
    }
    match r.get("at") {
        None | Some(Value::Null) => {
            if r.get("handle").is_some_and(|h| !h.is_null()) {
                p.add("`handle` is only for records with `at`");
            }
        }
        Some(Value::Object(at)) => {
            if durable == Some(false) {
                p.add(format!(
                    "kind `{kind}` is not durable, so it cannot carry `at`"
                ));
            }
            let mut q = Problems {
                what: "record.at",
                list: Vec::new(),
            };
            q.unknown(at, &["path", "range", "hash", "size"]);
            q.string(at, "path", true);
            q.string(at, "hash", true);
            if !at.get("size").is_some_and(Value::is_u64) {
                q.add("`size` must be a whole number");
            }
            match at.get("range") {
                None | Some(Value::Null) => {}
                Some(Value::Array(a))
                    if a.len() == 2
                        && a.iter().all(Value::is_u64)
                        && a[0].as_u64() <= a[1].as_u64() => {}
                Some(_) => q.add("`range` must be [start, end] with start <= end"),
            }
            p.list.extend(q.list);
            if let Some(h) = p.string(r, "handle", false)
                && chars(&h) > MAX_HANDLE_CHARS
            {
                p.add(format!(
                    "`handle` is longer than {MAX_HANDLE_CHARS} characters"
                ));
            }
        }
        Some(_) => p.add("`at` must be an object"),
    }
    match r.get("participants") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) if a.iter().all(Value::is_string) => {}
        Some(_) => p.add("`participants` must be a list of strings"),
    }
    p.one_of(r, "sensitivity", SENSITIVITY, false);
    p.list
}

/// Problems with a cursor line.
pub fn cursor(v: &Value) -> Vec<String> {
    let mut p = Problems {
        what: "cursor",
        list: Vec::new(),
    };
    match v.get("cursor") {
        Some(Value::String(c)) if chars(c) > MAX_CURSOR_CHARS => {
            p.add(format!("longer than {MAX_CURSOR_CHARS} characters"))
        }
        Some(Value::String(_)) => {}
        _ => p.add("`cursor` must be a string"),
    }
    if !v.get("more").is_some_and(Value::is_boolean) {
        p.add("`more` must be true or false");
    }
    p.list
}

/// Problems with an error line.
pub fn error(v: &Value) -> Vec<String> {
    let mut p = Problems {
        what: "error",
        list: Vec::new(),
    };
    match v.get("error").and_then(Value::as_object) {
        None => p.add("`error` must be an object"),
        Some(e) => {
            p.string(e, "code", true);
            p.string(e, "message", true);
        }
    }
    p.list
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn times() {
        assert!(is_rfc3339("2026-01-02T03:04:05Z"));
        assert!(is_rfc3339("2026-01-02T03:04:05.123Z"));
        assert!(is_rfc3339("2026-01-02T03:04:05+03:00"));
        assert!(!is_rfc3339("2026-01-02"));
        assert!(!is_rfc3339("2026-01-02T03:04:05"));
        assert!(!is_rfc3339("2026-01-02T03:04:05.Z"));
    }

    #[test]
    fn records() {
        let kinds = DeclaredKinds(vec![("message".into(), false), ("document".into(), true)]);
        let ok = json!({"key": "a", "kind": "message", "role": "person", "text": "hi"});
        assert!(record(&ok, &kinds).is_empty());
        let no_role = json!({"key": "a", "kind": "message"});
        assert_eq!(record(&no_role, &kinds).len(), 1);
        let undeclared = json!({"key": "a", "kind": "event"});
        assert_eq!(record(&undeclared, &kinds).len(), 1);
        let at_on_text_kind = json!({"key": "a", "kind": "message", "role": "agent", "at": {"path": "p", "hash": "h", "size": 1}});
        assert_eq!(record(&at_on_text_kind, &kinds).len(), 1);
        let long = json!({"key": "a", "kind": "document", "text": "x".repeat(MAX_TEXT_CHARS + 1)});
        assert_eq!(record(&long, &kinds).len(), 1);
    }

    #[test]
    fn threads() {
        let ok = json!({"key": "t", "started_by": "person", "project": "git.example.com/a/b"});
        assert!(thread(&ok).is_empty());
        // `started_by` may be left out: the node keeps the one it holds.
        let only = json!({"key": "t", "project": "git.example.com/a/b"});
        assert!(thread(&only).is_empty());
        let titled = json!({"key": "t", "title": "x"});
        assert!(thread(&titled).is_empty());
        let wrong = json!({"key": "t", "started_by": "robot"});
        assert_eq!(thread(&wrong).len(), 1);
        let null = json!({"key": "t", "project": null, "started_by": "person"});
        assert!(thread(&null).is_empty());
        for bad in [
            "https://git.example.com/a/b",
            "Git.example.com/a/b",
            "git.example.com/a/b.git",
            "git.example.com/a/b/",
            "/work/a",
            "",
        ] {
            let t = json!({"key": "t", "started_by": "agent", "project": bad});
            assert_eq!(thread(&t).len(), 1, "{bad}");
        }
        let t = json!({"key": "t", "started_by": "agent", "project": 5});
        assert_eq!(thread(&t).len(), 1);
    }

    #[test]
    fn reserved_names() {
        let mut m = json!({"protocol": 1, "name": "check", "version": "1", "title": "t", "reads": "r",
            "runs_on": "any", "needs": {}, "kinds": [{"kind": "event", "durable": false}],
            "suggests": {}, "config": {}, "backfill": false, "follow": false});
        assert_eq!(manifest(&m).len(), 1);
        m["name"] = json!("kit");
        assert_eq!(manifest(&m).len(), 1);
        m["name"] = json!("notes");
        assert!(manifest(&m).is_empty());
        m["since"] = json!(true);
        assert!(manifest(&m).is_empty());
        m["since"] = json!("yes");
        assert_eq!(manifest(&m).len(), 1);
    }

    #[test]
    fn capture_is_optional_and_accepts_only_declared_boundaries() {
        let mut m = json!({"protocol": 1, "name": "notes", "version": "1", "title": "t", "reads": "r",
            "runs_on": "any", "needs": {}, "kinds": [{"kind": "message", "durable": false}],
            "suggests": {}, "config": {}, "backfill": false, "follow": false});
        assert!(manifest(&m).is_empty());
        for capture in ["explicit_checkpoint", "host_history"] {
            m["capture"] = json!(capture);
            assert!(manifest(&m).is_empty());
        }
        for capture in [json!("unknown"), json!(true), Value::Null] {
            m["capture"] = capture;
            let errors = manifest(&m);
            assert_eq!(errors.len(), 1);
            assert!(errors[0].contains("`capture`"));
        }
    }

    #[test]
    fn lines() {
        assert_eq!(
            line_kind(&json!({"cursor": "c", "more": false})),
            Ok(LineKind::Cursor)
        );
        assert!(line_kind(&json!({"thread": {}, "record": {}})).is_err());
        assert!(cursor(&json!({"cursor": "c"})).len() == 1);
    }
}
