//! Polls individually selected provider histories and resource snapshots.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use timneh_adapter_kit::{
    Adapter, Capture, Collect, Error, Kind, KindSpec, Manifest, Needs, PROTOCOL, Record, RunsOn,
    Sensitivity, Suggests, hash, log, validate,
};

use crate::{Batch, CollectionBatch, credentials, gmail, http, slack};

mod jobs;
mod productivity;
mod ready;
mod work;

const MAX_RESOURCES: usize = 128;
// Leave room for worst-case Gmail page tokens and pending IDs in the cursor.
const MAX_GMAIL_LABELS: usize = 16;
const POLL_TIME: Duration = Duration::from_secs(35);
const RECORD_KINDS: [Kind; 2] = [Kind::Document, Kind::Event];

pub struct Linger;

pub(super) struct Snapshot {
    pub(super) kind: Kind,
    pub(super) text: String,
    pub(super) revision: Option<String>,
    pub(super) occurred_at: Option<String>,
    pub(super) ends_at: Option<String>,
    pub(super) data: Option<Value>,
    pub(super) account: Option<String>,
}

impl Snapshot {
    pub(super) fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            revision: None,
            occurred_at: None,
            ends_at: None,
            data: None,
            account: None,
        }
    }
}

impl Adapter for Linger {
    fn manifest(&self) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            name: "linger".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: "Linger".into(),
            reads: "Reads the data selected for each connected app.".into(),
            runs_on: RunsOn::Any,
            needs: Needs {
                paths: vec![],
                hosts: HOSTS.iter().map(|host| (*host).into()).collect(),
                access: vec![
                    "A local file naming each resource to read".into(),
                    "Read access and a local credential file for each selected resource".into(),
                ],
            },
            kinds: [Kind::Message, Kind::Document, Kind::Event]
                .into_iter()
                .map(|kind| KindSpec {
                    kind,
                    durable: false,
                    schema: None,
                })
                .collect(),
            suggests: Suggests {
                sensitivity: Some(Sensitivity::ThirdParty),
                ..Suggests::default()
            },
            config: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["sources_file"],
                "properties": {
                    "sources_file": {
                        "type": "string",
                        "description": "Absolute path to the local JSON resource selection"
                    },
                    "connectors": {
                        "type": "array",
                        "items": {"enum": CONNECTORS},
                        "minItems": 1,
                        "uniqueItems": true,
                        "description": "The connected apps to read. Resources of other apps are refused. Default: all"
                    }
                }
            }),
            backfill: true,
            follow: false,
            since: false,
        }
    }

    fn capture(&self) -> Option<Capture> {
        Some(Capture::HostHistory)
    }

    fn check(&self, config: &Value) -> Result<(), String> {
        let selection = Selection::load(config, Limit::Refuse)?;
        for entry in &selection.resources {
            entry.check_local().map_err(|error| error.message)?;
        }
        let sample = &selection.resources[0];
        http::with_deadline(Instant::now() + POLL_TIME, || sample.check_remote())
            .map_err(|error| error.message)
    }

    fn ready(&self, input: &Value) -> Result<Value, Error> {
        Ok(http::with_deadline(Instant::now() + POLL_TIME, || {
            ready::report(input)
        }))
    }

    fn collect(&self, call: &mut Collect) -> Result<(), Error> {
        let selection = Selection::load(&call.config, Limit::Skip).map_err(Error::config)?;
        let mut cursor = Cursor::load(call.cursor.as_deref(), &selection)?;
        let deadline = Instant::now() + POLL_TIME;
        let mut errors = Vec::new();
        let mut checkpointed = false;
        while !call.full() && !call.stopping() && Instant::now() < deadline {
            let (result, deadline_reached) =
                cursor.step_before_deadline(&selection, deadline, |entry, state| {
                    entry.poll(state, &mut CollectionBatch { call, deadline })
                })?;
            if let Step::Failed(error) = result {
                errors.push(error);
            }
            if cursor.next == selection.resources.len() {
                let (more, failures) = cursor.finish_round();
                cursor.write(call, more)?;
                if failures == 0 {
                    return Ok(());
                }
                let error = round_error(failures, errors);
                if more {
                    // Drain providers with known backlog while retaining
                    // every failed source's position for the next round.
                    log(error.message);
                    return Ok(());
                }
                return Err(error);
            }
            cursor.write(call, true)?;
            checkpointed = true;
            if deadline_reached {
                break;
            }
        }
        if !checkpointed {
            cursor.write(call, true)?;
        }
        Ok(())
    }
}

/// The error of a sweep with failed entries. Each entry's error already
/// names its resource and app, so the owner can see which one to fix.
fn round_error(failures: usize, mut errors: Vec<Error>) -> Error {
    if failures == 1 && errors.len() == 1 {
        return errors.remove(0);
    }
    let mut message = format!("{failures} selected resources could not be read");
    let named: Vec<_> = errors.iter().take(3).map(|e| e.message.as_str()).collect();
    if !named.is_empty() {
        message.push_str(": ");
        message.push_str(&named.join("; "));
    }
    Error::source(message)
}

/// Prefixes an entry's error with its resource name and app, which come
/// from the owner's selection, never from the provider.
fn named(entry: &Entry, error: Error) -> Error {
    let app = connector(&entry.kind).unwrap_or("unknown app");
    Error {
        code: error.code,
        message: format!("{} ({app}): {}", entry.name, error.message),
    }
}

const HOSTS: &[&str] = &[
    "api.calendly.com",
    "api.canva.com",
    "api.figma.com",
    "api.github.com",
    "api.higgsfield.ai",
    "api.linear.app",
    "api.notion.com",
    "discord.com",
    "graph.facebook.com",
    "graph.microsoft.com",
    "gmail.googleapis.com",
    "meet.googleapis.com",
    "oauth2.googleapis.com",
    "open.feishu.cn",
    "open.larksuite.com",
    "public-api.granola.ai",
    "queue.fal.run",
    "slack.com",
    "www.googleapis.com",
];

/// The connected apps a source can enable, as `connectors` names them.
pub(crate) const CONNECTORS: [&str; 19] = [
    "gmail",
    "slack",
    "outlook-mail",
    "outlook-calendar",
    "google-calendar",
    "google-drive",
    "google-meet",
    "calendly",
    "canva",
    "github",
    "notion",
    "discord",
    "figma",
    "linear",
    "facebook",
    "granola",
    "lark-mail",
    "higgsfield",
    "fal",
];

/// The connector that reads a resource kind.
fn connector(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "gmail-label" => "gmail",
        "slack-channel" => "slack",
        "outlook-mail" => "outlook-mail",
        "outlook-calendar" => "outlook-calendar",
        "google-calendar" => "google-calendar",
        "google-drive" => "google-drive",
        "google-meet" => "google-meet",
        "calendly" => "calendly",
        "canva" => "canva",
        "github-issue" | "github-pull-request" => "github",
        "notion-page" => "notion",
        "discord-message" => "discord",
        "figma-node" => "figma",
        "linear-issue" => "linear",
        "facebook-page-post" => "facebook",
        "granola-note" => "granola",
        "lark-mail" => "lark-mail",
        "higgsfield-job" => "higgsfield",
        "fal-job" => "fal",
        _ => return None,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    sources_file: String,
    #[serde(default)]
    connectors: Option<Vec<String>>,
}

impl Config {
    /// The enabled connectors, or `None` when every connector is enabled.
    fn enabled(&self) -> Result<Option<BTreeSet<&str>>, String> {
        let Some(list) = &self.connectors else {
            return Ok(None);
        };
        let mut enabled = BTreeSet::new();
        for name in list {
            let known = CONNECTORS
                .iter()
                .find(|known| **known == name.as_str())
                .ok_or_else(|| format!("Unknown connector {}", clean(name)))?;
            if !enabled.insert(*known) {
                return Err(format!("Connector {known} is listed twice"));
            }
        }
        if enabled.is_empty() {
            return Err("Enable at least one connector".into());
        }
        Ok(Some(enabled))
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(32).collect()
}

/// What a selection does with resources whose connector is not enabled.
#[derive(Clone, Copy)]
enum Limit {
    /// Approval refuses the selection.
    Refuse,
    /// Collection leaves them out.
    Skip,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    resources: Vec<Entry>,
}

impl Selection {
    fn load(config: &Value, limit: Limit) -> Result<Self, String> {
        let config: Config = serde_json::from_value(config.clone()).map_err(
            |_| "Resource collection requires one sources_file setting and optional connectors",
        )?;
        let enabled = config.enabled()?;
        if !Path::new(&config.sources_file).is_absolute() {
            return Err("The resource selection path must be absolute".into());
        }
        let selection = credentials(&config.sources_file)
            .map_err(|_| "Could not read the local JSON resource selection")?;
        let selection = Self::parse(selection)?;
        match enabled {
            Some(enabled) => selection.limit(&enabled, limit),
            None => Ok(selection),
        }
    }

    /// Keeps the resources whose connector is enabled.
    fn limit(mut self, enabled: &BTreeSet<&str>, limit: Limit) -> Result<Self, String> {
        let allowed = |entry: &Entry| connector(&entry.kind).is_some_and(|c| enabled.contains(c));
        if let (Limit::Refuse, Some(entry)) =
            (limit, self.resources.iter().find(|entry| !allowed(entry)))
        {
            return Err(format!(
                "Resource {} uses {}, which is not enabled for this source",
                entry.name,
                connector(&entry.kind).unwrap_or("an unknown connector")
            ));
        }
        let before = self.resources.len();
        self.resources.retain(allowed);
        if self.resources.is_empty() {
            return Err("No selected resource uses an enabled connector".into());
        }
        if self.resources.len() < before {
            log(format!(
                "{} selected resources use connectors that are not enabled and were left out",
                before - self.resources.len()
            ));
        }
        Ok(self)
    }

    fn parse(value: Value) -> Result<Self, String> {
        let mut selection: Self =
            serde_json::from_value(value).map_err(|_| "Invalid resource selection format")?;
        if !(1..=MAX_RESOURCES).contains(&selection.resources.len()) {
            return Err(format!("Select between 1 and {MAX_RESOURCES} resources"));
        }
        selection
            .resources
            .sort_unstable_by(|a, b| a.name.cmp(&b.name));
        if selection
            .resources
            .windows(2)
            .any(|pair| pair[0].name == pair[1].name)
        {
            return Err("Selected resource names must be unique".into());
        }
        for entry in &selection.resources {
            entry.validate()?;
        }
        if selection
            .resources
            .iter()
            .filter(|entry| entry.kind == "gmail-label")
            .count()
            > MAX_GMAIL_LABELS
        {
            return Err(format!("Select at most {MAX_GMAIL_LABELS} Gmail labels"));
        }
        Ok(selection)
    }

    fn fingerprint(&self) -> String {
        let keys: Vec<_> = self.resources.iter().map(Entry::binding).collect();
        digest(&json!(keys))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    kind: String,
    id: String,
    credential_file: String,
}

impl Entry {
    fn validate(&self) -> Result<(), String> {
        if !(1..=64).contains(&self.name.len())
            || !self
                .name
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("Resource names must use lowercase letters, digits and hyphens".into());
        }
        if !productivity::KINDS.contains(&self.kind.as_str())
            && !work::KINDS.contains(&self.kind.as_str())
            && !jobs::KINDS.contains(&self.kind.as_str())
            && !matches!(self.kind.as_str(), "gmail-label" | "slack-channel")
        {
            return Err("Unknown resource kind".into());
        }
        if !(1..=1024).contains(&self.id.len()) || self.id.chars().any(char::is_control) {
            return Err("Invalid resource ID".into());
        }
        if !Path::new(&self.credential_file).is_absolute() {
            return Err("Resource credential paths must be absolute".into());
        }
        if self.kind == "gmail-label" && !gmail::valid_id(&self.id) {
            return Err("Invalid Gmail label ID".into());
        }
        if self.kind == "slack-channel" && !slack::valid_channel(&self.id) {
            return Err("Invalid Slack channel ID".into());
        }
        Ok(())
    }

    fn binding(&self) -> String {
        digest(&json!([
            self.name,
            self.kind,
            self.id,
            self.credential_file
        ]))
    }

    fn check_local(&self) -> Result<(), Error> {
        match self.kind.as_str() {
            "gmail-label" => return gmail::check_local(&self.credential_file),
            "slack-channel" => return slack::check_local(&self.id, &self.credential_file),
            _ => {}
        }
        let credential = credentials(&self.credential_file).map_err(Error::config)?;
        if productivity::KINDS.contains(&self.kind.as_str()) {
            productivity::validate(&self.kind, &self.id, &credential)
        } else if work::KINDS.contains(&self.kind.as_str()) {
            work::validate(&self.kind, &self.id, &credential)
        } else {
            jobs::validate(&self.kind, &self.id, &credential)
        }
    }

    fn check_remote(&self) -> Result<(), Error> {
        match self.kind.as_str() {
            "gmail-label" => gmail::check(&self.id, &self.credential_file),
            "slack-channel" => slack::check(&self.id, &self.credential_file),
            _ => self
                .snapshot()
                .and_then(|snapshot| self.change(None, snapshot))
                .map(drop),
        }
    }

    fn poll(&self, state: &mut SourceState, batch: &mut impl Batch) -> Result<bool, Error> {
        match state {
            SourceState::Gmail(cursor) => {
                gmail::poll(&self.id, &self.credential_file, cursor, batch)
            }
            SourceState::Slack(cursor) => {
                slack::poll(&self.id, &self.credential_file, cursor, batch)
            }
            SourceState::Snapshot(version) => {
                self.poll_snapshot(version, Entry::snapshot, |record| batch.write(None, record))
            }
        }
    }

    fn poll_snapshot(
        &self,
        version: &mut Option<Version>,
        fetch: impl FnOnce(&Entry) -> Result<Snapshot, Error>,
        emit: impl FnOnce(Record) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        if let Some((next, record)) = self.change(version.as_ref(), fetch(self)?)? {
            emit(record)?;
            *version = Some(next);
        }
        Ok(false)
    }

    fn snapshot(&self) -> Result<Snapshot, Error> {
        let credential = credentials(&self.credential_file).map_err(Error::config)?;
        if productivity::KINDS.contains(&self.kind.as_str()) {
            productivity::fetch(&self.kind, &self.id, &credential)
        } else if work::KINDS.contains(&self.kind.as_str()) {
            work::fetch(&self.kind, &self.id, &credential)
        } else {
            jobs::fetch(&self.kind, &self.id, &credential)
        }
    }

    fn change(
        &self,
        previous: Option<&Version>,
        snapshot: Snapshot,
    ) -> Result<Option<(Version, Record)>, Error> {
        if !RECORD_KINDS.contains(&snapshot.kind)
            || snapshot.text.trim().is_empty()
            || snapshot
                .occurred_at
                .as_deref()
                .is_some_and(|time| !validate::is_rfc3339(time))
            || snapshot
                .ends_at
                .as_deref()
                .is_some_and(|time| !validate::is_rfc3339(time))
        {
            return Err(Error::source(
                "Provider returned an invalid resource snapshot",
            ));
        }
        // The owner keeps the credential file bound to the same account for
        // providers that do not report a stable account identifier.
        let identity = digest(&json!([self.name, self.kind, self.id, snapshot.account]));
        if previous.is_some_and(|version| version.identity != identity) {
            return Err(Error::cursor(
                "A selected resource account changed; start a new source",
            ));
        }
        let content = digest(&json!([
            snapshot.kind,
            snapshot.text,
            snapshot.revision,
            snapshot.occurred_at,
            snapshot.ends_at,
            snapshot.data,
        ]));
        if previous.is_some_and(|version| version.content == content) {
            return Ok(None);
        }

        // A return to an earlier snapshot gets a new key, while retrying from
        // the same cursor with the same snapshot recreates the same key.
        let revision = digest(&json!([previous.map(|version| &version.revision), content]));
        let version = Version {
            identity,
            content,
            revision,
        };
        let mut record = Record::new(version.key(), snapshot.kind)
            .text(snapshot.text)
            .sensitivity(Sensitivity::ThirdParty);
        record.occurred_at = snapshot.occurred_at;
        record.ends_at = snapshot.ends_at;
        record.replaces = previous.map(Version::key);
        let mut data = json!({"source": {
            "name": self.name,
            "reader": self.kind,
            "binding": version.identity,
        }});
        if let Some(provider) = snapshot.data {
            data["snapshot"] = provider;
        }
        if validate::json_chars(&data) > validate::MAX_DATA_CHARS {
            return Err(Error::source(
                "Provider resource metadata exceeds the record limit",
            ));
        }
        record.data = Some(data);
        Ok(Some((version, record)))
    }
}

fn digest(value: &Value) -> String {
    hash::hex(value.to_string().as_bytes())
}

fn valid_digest(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Version {
    identity: String,
    content: String,
    revision: String,
}

impl Version {
    fn key(&self) -> String {
        format!("resource:{}:{}", self.identity, self.revision)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SourceState {
    Gmail(Option<gmail::Cursor>),
    Slack(Option<slack::Cursor>),
    Snapshot(Option<Version>),
}

impl SourceState {
    fn new(entry: &Entry) -> Self {
        match entry.kind.as_str() {
            "gmail-label" => Self::Gmail(None),
            "slack-channel" => Self::Slack(None),
            _ => Self::Snapshot(None),
        }
    }

    fn validate(&self, entry: &Entry) -> Result<(), Error> {
        match (self, entry.kind.as_str()) {
            (Self::Gmail(cursor), "gmail-label") => {
                cursor.as_ref().map_or(Ok(()), gmail::Cursor::validate)
            }
            (Self::Slack(cursor), "slack-channel") => {
                cursor.as_ref().map_or(Ok(()), slack::Cursor::validate)
            }
            (Self::Snapshot(version), kind) if !matches!(kind, "gmail-label" | "slack-channel") => {
                if version.as_ref().is_none_or(|version| {
                    valid_digest(&version.identity)
                        && valid_digest(&version.content)
                        && valid_digest(&version.revision)
                }) {
                    Ok(())
                } else {
                    Err(Error::cursor("Invalid resource revision in Linger cursor"))
                }
            }
            _ => Err(Error::cursor("Linger cursor has the wrong source kind")),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    format: u8,
    selection: String,
    next: usize,
    states: BTreeMap<String, SourceState>,
    failures: usize,
    more: bool,
}

enum Step {
    Visited,
    Failed(Error),
}

impl Cursor {
    fn load(raw: Option<&str>, selection: &Selection) -> Result<Self, Error> {
        let fingerprint = selection.fingerprint();
        let Some(raw) = raw else {
            return Ok(Self {
                format: 1,
                selection: fingerprint,
                next: 0,
                states: BTreeMap::new(),
                failures: 0,
                more: false,
            });
        };

        let invalid = || Error::cursor("Invalid Linger cursor");
        let mut cursor: Self = serde_json::from_str(raw).map_err(|_| invalid())?;
        if cursor.format != 1
            || !valid_digest(&cursor.selection)
            || cursor.states.len() > MAX_RESOURCES
            || cursor.next >= MAX_RESOURCES
            || cursor.failures > cursor.next
            || (cursor.next == 0 && cursor.more)
            || !cursor.states.keys().all(|key| valid_digest(key))
        {
            return Err(invalid());
        }
        let selected: BTreeSet<_> = selection.resources.iter().map(Entry::binding).collect();
        if cursor.selection != fingerprint {
            cursor
                .states
                .retain(|binding, _| selected.contains(binding));
            cursor.selection = fingerprint;
            cursor.next = 0;
            cursor.failures = 0;
            cursor.more = false;
        } else if !cursor
            .states
            .keys()
            .all(|binding| selected.contains(binding))
        {
            return Err(invalid());
        }
        if cursor.next >= selection.resources.len() {
            return Err(invalid());
        }
        for entry in &selection.resources {
            if let Some(state) = cursor.states.get(&entry.binding()) {
                state.validate(entry)?;
            }
        }
        Ok(cursor)
    }

    fn step_before_deadline(
        &mut self,
        selection: &Selection,
        deadline: Instant,
        poll: impl FnOnce(&Entry, &mut SourceState) -> Result<bool, Error>,
    ) -> Result<(Step, bool), Error> {
        http::with_deadline(deadline, || {
            let step = self.step(selection, poll)?;
            Ok((step, http::remaining_time() == Some(Duration::ZERO)))
        })
    }

    fn step(
        &mut self,
        selection: &Selection,
        poll: impl FnOnce(&Entry, &mut SourceState) -> Result<bool, Error>,
    ) -> Result<Step, Error> {
        let entry = &selection.resources[self.next];
        let state = self
            .states
            .entry(entry.binding())
            .or_insert_with(|| SourceState::new(entry));
        let step = match poll(entry, state) {
            Ok(more) => {
                self.more |= more;
                Step::Visited
            }
            Err(error)
                if matches!(
                    error.code.as_str(),
                    "output_closed" | "limit_reached" | "invalid_output" | "too_large"
                ) =>
            {
                return Err(error);
            }
            Err(error) => {
                self.failures += 1;
                Step::Failed(named(entry, error))
            }
        };
        self.next += 1;
        Ok(step)
    }

    fn finish_round(&mut self) -> (bool, usize) {
        self.next = 0;
        (
            std::mem::take(&mut self.more),
            std::mem::take(&mut self.failures),
        )
    }

    fn write(&self, call: &mut Collect, more: bool) -> Result<(), Error> {
        let encoded = serde_json::to_string(self)
            .map_err(|_| Error::cursor("Could not encode Linger cursor"))?;
        Ok(call.cursor(&encoded, more)?)
    }
}

#[cfg(test)]
#[path = "resources_tests.rs"]
mod tests;
