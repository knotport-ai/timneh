//! What the folder says about each conversation besides its transcripts:
//! the working directory, from `runtime/kimi-code/home/session_index.jsonl`
//! (one line per session: `sessionId`, `sessionDir`, `workDir`, where a
//! conversation's session id is its transcript name), and the title, from
//! `kimi-agent/conversation-titles.json` beside the folder's grandparent
//! (an object keyed by the `meta.conversationKey` of the transcript lines).
//! Both files are small and read whole, again whenever they change.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use timneh_adapter_kit::lines::Lines;
use timneh_adapter_kit::{Projects, StartedBy, Thread, Value, hash, json, serde_json, time};

use crate::discover::Transcript;

pub const INDEX: &str = "runtime/kimi-code/home/session_index.jsonl";

/// The program that held the conversations.
const CLIENT: &str = "kimi-desktop";

/// How far the search for a conversation's first words reads.
const HEAD_LIMIT: u64 = 16 << 20;

/// The title mark of a thread named by its first words.
const NO_TITLE: &str = "-";

/// When a file last changed and its size, to read it again only then.
type Stamp = Option<(i64, u64)>;

fn stamp(path: &Path) -> Stamp {
    let md = fs::metadata(path).ok()?;
    Some((md.modified().map(time::system_ms).unwrap_or(0), md.len()))
}

fn s<'v>(v: &'v Value, k: &str) -> Option<&'v str> {
    v.get(k).and_then(Value::as_str)
}

/// The words of a transcript line's `content`.
pub fn words(v: &Value) -> Option<String> {
    let text = match v.get("content")? {
        Value::String(t) => t.trim().to_string(),
        Value::Array(a) => a
            .iter()
            .filter(|b| s(b, "type").is_none_or(|t| t == "text"))
            .filter_map(|b| s(b, "text"))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// True when a line of `role` holds words said, not tool output or
/// something else: its `meta.sourceType`, when given, ends in `:text`.
pub fn said(v: &Value) -> bool {
    v.pointer("/meta/sourceType")
        .and_then(Value::as_str)
        .is_none_or(|t| t.ends_with(":text"))
}

/// The start of a text, for a title: the first line, at most 80 characters.
pub fn title_from(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('\u{2026}');
    }
    Some(t)
}

/// What a conversation's first lines say.
#[derive(Debug, Clone)]
struct Head {
    started_at: Option<String>,
    started_by: StartedBy,
    key: Option<String>,
    first_words: Option<String>,
}

fn head(path: &Path) -> Option<Head> {
    let f = File::open(path).ok()?;
    let mut lines = Lines::new(f, 0, Vec::new());
    let mut buf = Vec::new();
    let mut h: Option<Head> = None;
    while let Ok(Some(start)) = lines.next_line(&mut buf) {
        if start > HEAD_LIMIT {
            break;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        let role = s(&v, "role");
        let h = h.get_or_insert_with(|| Head {
            started_at: s(&v, "ts").and_then(time::normalize),
            started_by: if role == Some("user") {
                StartedBy::Person
            } else {
                StartedBy::Agent
            },
            key: None,
            first_words: None,
        });
        if h.key.is_none() {
            h.key = v
                .pointer("/meta/conversationKey")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if h.first_words.is_none() && role == Some("user") && said(&v) {
            h.first_words = words(&v);
        }
        if h.key.is_some() && h.first_words.is_some() {
            break;
        }
    }
    h
}

/// The working directory of each session, by session id.
fn read_index(path: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(f) = File::open(path) else {
        return out;
    };
    let mut lines = Lines::new(f, 0, Vec::new());
    let mut buf = Vec::new();
    while let Ok(Some(_)) = lines.next_line(&mut buf) {
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        if let (Some(id), Some(dir)) = (s(&v, "sessionId"), s(&v, "workDir"))
            && Path::new(dir).is_absolute()
            && !dir.chars().any(char::is_control)
        {
            out.insert(id.to_string(), dir.to_string());
        }
    }
    out
}

/// Each conversation's title, by conversation key.
fn read_titles(path: &Path) -> HashMap<String, String> {
    let Ok(text) = fs::read(path) else {
        return HashMap::new();
    };
    let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(&text) else {
        return HashMap::new();
    };
    o.into_iter()
        .filter_map(|(k, v)| {
            let t = match &v {
                Value::String(t) => t.as_str(),
                Value::Object(_) => s(&v, "title")?,
                _ => return None,
            };
            let t = t.trim();
            (!t.is_empty()).then(|| (k, t.to_string()))
        })
        .collect()
}

/// Keeps `t` in `first` if it is the earliest transcript of its
/// conversation so far. Returns true when it was kept.
fn earliest(first: &mut HashMap<String, Transcript>, t: &Transcript) -> bool {
    let earlier = first
        .get(&t.conversation)
        .is_none_or(|f| (t.day_number, &t.rel) < (f.day_number, &f.rel));
    if earlier {
        first.insert(t.conversation.clone(), t.clone());
    }
    earlier
}

/// The conversations of one folder.
pub struct Conversations {
    index_path: PathBuf,
    titles_path: Option<PathBuf>,
    index_stamp: Stamp,
    titles_stamp: Stamp,
    places: HashMap<String, String>,
    titles: HashMap<String, String>,
    /// The earliest transcript of each conversation.
    first: HashMap<String, Transcript>,
    /// First lines read in this call.
    heads: HashMap<String, Head>,
}

impl Conversations {
    pub fn new(root: &Path) -> Self {
        Conversations {
            index_path: root.join(INDEX),
            titles_path: root
                .parent()
                .and_then(Path::parent)
                .map(|p| p.join("kimi-agent").join("conversation-titles.json")),
            index_stamp: None,
            titles_stamp: None,
            places: HashMap::new(),
            titles: HashMap::new(),
            first: HashMap::new(),
            heads: HashMap::new(),
        }
    }

    /// Reads the session index and the titles again if they changed.
    /// Returns true when the titles changed.
    pub fn refresh(&mut self) -> bool {
        let now = stamp(&self.index_path);
        if now != self.index_stamp {
            self.index_stamp = now;
            self.places = read_index(&self.index_path);
        }
        let Some(path) = &self.titles_path else {
            return false;
        };
        let now = stamp(path);
        if now == self.titles_stamp {
            return false;
        }
        self.titles_stamp = now;
        self.titles = read_titles(path);
        true
    }

    pub fn titles_stamp(&self) -> Stamp {
        self.titles_stamp
    }

    /// Notes a transcript; the earliest of a conversation describes it.
    pub fn note(&mut self, t: &Transcript) {
        if earliest(&mut self.first, t) {
            self.heads.remove(&t.conversation);
        }
    }

    /// Starts again from a full listing.
    pub fn relist(&mut self, files: &[Transcript]) {
        let mut first = HashMap::new();
        for t in files {
            earliest(&mut first, t);
        }
        let old = &self.first;
        self.heads
            .retain(|c, _| old.get(c).map(|f| &f.rel) == first.get(c).map(|f| &f.rel));
        self.first = first;
    }

    /// The conversations listed.
    pub fn listed(&self) -> HashSet<String> {
        self.first.keys().cloned().collect()
    }

    pub fn place(&self, conversation: &str) -> Option<&str> {
        self.places.get(conversation).map(String::as_str)
    }

    fn head(&mut self, conversation: &str) -> Option<Head> {
        if let Some(h) = self.heads.get(conversation) {
            return Some(h.clone());
        }
        let h = head(&self.first.get(conversation)?.path)?;
        // Kept only once the file has a line with a time.
        if h.started_at.is_some() {
            self.heads.insert(conversation.to_string(), h.clone());
        }
        Some(h)
    }

    /// The conversation's title from the titles file, if it has one.
    fn named(&mut self, conversation: &str) -> Option<String> {
        let key = self.head(conversation)?.key?;
        self.titles.get(&key).cloned()
    }

    /// What marks the title a thread was given: a hash of its name, or
    /// [`NO_TITLE`] when it has none and its first words name it.
    pub fn mark(&mut self, conversation: &str) -> String {
        match self.named(conversation) {
            Some(t) => hash::short(t.as_bytes()),
            None => NO_TITLE.into(),
        }
    }

    /// The conversation's thread, and the mark of its title.
    pub fn describe(&mut self, conversation: &str, projects: &Projects) -> (Thread, String) {
        let h = self.head(conversation);
        let started_by = h.as_ref().map_or(StartedBy::Person, |h| h.started_by);
        let mut t = Thread::new(conversation, started_by);
        t.place = self.place(conversation).map(str::to_string);
        t.project = t.place.as_deref().and_then(|p| projects.of_folder(p));
        t.started_at = h.as_ref().and_then(|h| h.started_at.clone());
        t.client = Some(CLIENT.into());
        let named = self.named(conversation);
        let mark = named
            .as_deref()
            .map_or(NO_TITLE.into(), |n| hash::short(n.as_bytes()));
        t.title = named.or_else(|| {
            h.and_then(|h| h.first_words)
                .as_deref()
                .and_then(title_from)
        });
        (t, mark)
    }
}

/// The title mark each thread was last written with, by a hash of its
/// key, and the titles file's stamp then. Kept in the folder's cursor.
#[derive(Debug, Default, PartialEq)]
pub struct Titled {
    marks: BTreeMap<String, String>,
    pub stamp: Stamp,
}

impl Titled {
    pub fn decode(v: &Value) -> Self {
        let marks = v
            .get("t")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .filter_map(|(k, m)| Some((k.clone(), m.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let stamp = v
            .get("s")
            .and_then(Value::as_array)
            .and_then(|a| Some((a.first()?.as_i64()?, a.get(1)?.as_u64()?)));
        Titled { marks, stamp }
    }

    pub fn encode(&self) -> Value {
        if self.marks.is_empty() && self.stamp.is_none() {
            return Value::Null;
        }
        let mut v = json!({"t": self.marks});
        if let Some((m, n)) = self.stamp {
            v["s"] = json!([m, n]);
        }
        v
    }

    pub fn get(&self, conversation: &str) -> Option<&str> {
        self.marks
            .get(&hash::short(conversation.as_bytes()))
            .map(String::as_str)
    }

    pub fn set(&mut self, conversation: &str, mark: String) {
        self.marks
            .insert(hash::short(conversation.as_bytes()), mark);
    }

    /// Forgets the threads of conversations no longer listed.
    pub fn keep_only(&mut self, listed: &HashSet<String>) {
        let ids: HashSet<String> = listed.iter().map(|c| hash::short(c.as_bytes())).collect();
        self.marks.retain(|k, _| ids.contains(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titled_round_trip() {
        let mut t = Titled::default();
        assert_eq!(t.encode(), Value::Null);
        t.set("conv-1", "abcdefgh".into());
        t.stamp = Some((5, 6));
        let back = Titled::decode(&t.encode());
        assert_eq!(back, t);
        assert_eq!(back.get("conv-1"), Some("abcdefgh"));
        let mut kept = back;
        kept.keep_only(&HashSet::new());
        assert!(kept.get("conv-1").is_none());
    }

    #[test]
    fn words_and_kinds() {
        let line = json!({"role": "assistant", "content": "  done  ", "meta": {"sourceType": "x:assistant:text"}});
        assert_eq!(words(&line).as_deref(), Some("done"));
        assert!(said(&line));
        let tool = json!({"role": "tool", "content": "out", "meta": {"sourceType": "x:assistant:tool-result"}});
        assert!(!said(&tool));
        assert!(said(&json!({"role": "user", "content": "hi"})));
    }
}
