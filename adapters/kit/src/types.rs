//! The objects an adapter prints: the manifest, threads and records.
//!
//! Field names and values follow the adapter contract. Optional fields are
//! left out of the output when they are `None`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version this kit speaks.
pub const PROTOCOL: u32 = 1;

/// The base manifest printed by `describe`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub protocol: u32,
    /// Lower case letters, digits and hyphens.
    pub name: String,
    pub version: String,
    /// A few words for the approval page.
    pub title: String,
    /// One sentence: what the adapter reads.
    pub reads: String,
    pub runs_on: RunsOn,
    pub needs: Needs,
    pub kinds: Vec<KindSpec>,
    pub suggests: Suggests,
    /// A JSON Schema for the adapter's settings.
    pub config: Value,
    pub backfill: bool,
    pub follow: bool,
    /// Whether `collect` honours `since` on a fresh start. False when the
    /// manifest leaves it out.
    #[serde(default)]
    pub since: bool,
}

/// A source's capture boundary, declared by the adapter when available.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capture {
    /// Reads history after the host has written it. No native per-fragment refusal.
    HostHistory,
    /// Its writer can refuse one selected note before creating a local checkpoint.
    ExplicitCheckpoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunsOn {
    /// Must run where the source is.
    Device,
    /// Can run anywhere.
    Any,
}

/// What the adapter needs on the machine.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Needs {
    pub paths: Vec<String>,
    pub hosts: Vec<String>,
    pub access: Vec<String>,
}

/// One record kind the adapter emits.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KindSpec {
    pub kind: Kind,
    /// True when the source keeps such items at a stable path.
    pub durable: bool,
    /// An optional JSON Schema for `data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// The profile, sensitivity and retention the adapter suggests.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Suggests {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<Sensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_days: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Message,
    Document,
    Event,
    Activity,
    Sample,
    Media,
    Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Person,
    Agent,
    Peer,
    Tool,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    Normal,
    Sensitive,
    ThirdParty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartedBy {
    Person,
    Agent,
    System,
}

/// A thread groups the records of one conversation or one session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    /// The source's own identifier for the thread.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Where it happened; for an agent session, the working directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Which program held it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The repository the work is in, in the normal form of
    /// [`crate::normal_project`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Who began it. May be left out for a thread the node already holds,
    /// which keeps its own, such as [`Thread::project_only`]; a new thread
    /// needs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<StartedBy>,
    /// The `key` of the thread this one came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// When it began, as an RFC 3339 time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
}

impl Thread {
    pub fn new(key: impl Into<String>, started_by: StartedBy) -> Self {
        Thread {
            key: key.into(),
            title: None,
            place: None,
            client: None,
            project: None,
            started_by: Some(started_by),
            parent: None,
            started_at: None,
        }
    }

    /// A line that sets the project of a thread the node already holds and
    /// changes nothing else: every field left out keeps what the node has.
    pub fn project_only(key: impl Into<String>, project: impl Into<String>) -> Self {
        Thread {
            key: key.into(),
            title: None,
            place: None,
            client: None,
            project: Some(project.into()),
            started_by: None,
            parent: None,
            started_at: None,
        }
    }
}

/// Where the content of a durable item is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct At {
    pub path: String,
    /// Bytes `[start, end)` of the file, when the item is part of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[u64; 2]>,
    pub hash: String,
    pub size: u64,
}

/// One item read from the source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The source's own identifier for the item. Stable across reads.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// The item's place in its thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participants: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<Sensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// Set by the kit when `text` was cut to fit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

impl Record {
    pub fn new(key: impl Into<String>, kind: Kind) -> Self {
        Record {
            key: key.into(),
            thread: None,
            seq: None,
            kind,
            role: None,
            occurred_at: None,
            ends_at: None,
            text: None,
            data: None,
            at: None,
            handle: None,
            participants: None,
            sensitivity: None,
            replaces: None,
            truncated: None,
        }
    }

    /// A `message` said by `role`.
    pub fn message(key: impl Into<String>, role: Role, text: impl Into<String>) -> Self {
        let mut r = Record::new(key, Kind::Message);
        r.role = Some(role);
        r.text = Some(text.into());
        r
    }

    pub fn thread(mut self, thread: impl Into<String>) -> Self {
        self.thread = Some(thread.into());
        self
    }

    pub fn seq(mut self, seq: i64) -> Self {
        self.seq = Some(seq);
        self
    }

    pub fn occurred_at(mut self, at: impl Into<String>) -> Self {
        self.occurred_at = Some(at.into());
        self
    }

    pub fn ends_at(mut self, at: impl Into<String>) -> Self {
        self.ends_at = Some(at.into());
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn sensitivity(mut self, s: Sensitivity) -> Self {
        self.sensitivity = Some(s);
        self
    }

    pub fn replaces(mut self, key: impl Into<String>) -> Self {
        self.replaces = Some(key.into());
        self
    }

    pub fn participants(mut self, who: Vec<String>) -> Self {
        self.participants = Some(who);
        self
    }
}
