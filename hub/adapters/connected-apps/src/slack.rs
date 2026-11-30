use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use timneh_adapter_kit::{Error, Record, Role, Sensitivity, StartedBy, Thread, time::rfc3339_ms};

use crate::{Batch, credentials, http};

const AUTH_URL: &str = "https://slack.com/api/auth.test";
const HISTORY_URL: &str = "https://slack.com/api/conversations.history";
const SECOND: i64 = 1_000_000;
const MAX_TIMESTAMP: i64 = 253_402_300_799 * SECOND + SECOND - 1;

pub(super) fn valid_channel(channel: &str) -> bool {
    (channel.starts_with('C') || channel.starts_with('G')) && identifier(channel)
}

pub(super) fn check_local(channel: &str, credential_file: &str) -> Result<(), Error> {
    Source::new(channel, credential_file).map(drop)
}

pub(super) fn check(channel: &str, credential_file: &str) -> Result<(), Error> {
    let source = Source::new(channel, credential_file)?;
    source.workspace()?;
    let history = source.history(0, None, "1")?;
    Page::parse(&history, 0, None)?;
    Ok(())
}

pub(super) fn poll(
    channel: &str,
    credential_file: &str,
    slot: &mut Option<Cursor>,
    batch: &mut impl Batch,
) -> Result<bool, Error> {
    let source = Source::new(channel, credential_file)?;
    let team = source.workspace()?;
    let state = Cursor::start(slot, &team, channel, None)?;
    let key = format!("slack:{team}:{channel}");
    let mut thread = Thread::new(&key, StartedBy::Person);
    thread.client = Some("Slack".into());

    let page = source.history(state.floor, state.before, "100")?;
    let page = Page::parse(&page, state.floor, state.before)?;
    for (ts, entry) in page.messages {
        if !batch.available() {
            return Ok(true);
        }
        if let Some(record) = record(&key, ts, entry) {
            batch.write(Some(thread.clone()), record)?;
        }
        state.advance(ts);
    }
    if !page.more {
        state.finish();
    }
    Ok(page.more)
}

struct Source {
    channel: String,
    token: String,
}

impl Source {
    fn new(channel: &str, credential_file: &str) -> Result<Self, Error> {
        let credential = credentials(credential_file).map_err(Error::config)?;
        let token = credential["token"]
            .as_str()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| Error::config("Slack credential file requires a token"))?;
        Ok(Self {
            channel: channel.into(),
            token: token.into(),
        })
    }

    fn workspace(&self) -> Result<String, Error> {
        let response = checked(http::post(AUTH_URL, &self.token, &[]))?;
        response["team_id"]
            .as_str()
            .filter(|s| s.starts_with('T') && identifier(s))
            .map(str::to_owned)
            .ok_or_else(|| Error::source("Slack did not identify a workspace"))
    }

    fn history(&self, floor: i64, before: Option<i64>, limit: &str) -> Result<Value, Error> {
        let floor = format_timestamp(floor);
        let before = before.map(format_timestamp);
        let mut query = vec![
            ("channel", self.channel.as_str()),
            ("oldest", floor.as_str()),
            ("inclusive", "false"),
            ("limit", limit),
        ];
        if let Some(before) = &before {
            query.push(("latest", before));
        }
        let mut seen = HashSet::new();
        let mut next: Option<String> = None;
        loop {
            let mut query = query.clone();
            if let Some(next) = &next {
                query.push(("cursor", next.as_str()));
            }
            let value = checked(http::get(HISTORY_URL, &self.token, &query))?;
            let messages = value["messages"].as_array().ok_or_else(invalid_history)?;
            // A cursor can lead through an empty page. Resume by timestamp as
            // soon as a message is available, so saved cursors cannot expire.
            match next_cursor(&value) {
                Some(cursor) if messages.is_empty() => {
                    if seen.len() >= 20 || !seen.insert(cursor.to_owned()) {
                        return Err(invalid_history());
                    }
                    next = Some(cursor.to_owned());
                }
                _ => return Ok(value),
            }
        }
    }
}

fn checked(response: Result<Value, http::HttpError>) -> Result<Value, Error> {
    let response = response.map_err(|e| match e.status {
        Some(429) => Error::source("Slack rate limit reached"),
        Some(401 | 403) => Error::source("Slack denied access"),
        _ => Error::source("Slack request failed"),
    })?;
    match response["ok"].as_bool() {
        Some(true) => Ok(response),
        _ => {
            let message = match response["error"].as_str() {
                Some(
                    "missing_scope" | "channel_not_found" | "not_in_channel" | "no_permission",
                ) => "Slack denied access to the configured channel",
                Some("invalid_auth" | "not_authed" | "token_revoked" | "token_expired") => {
                    "Slack did not accept the credential"
                }
                Some("ratelimited") => "Slack rate limit reached",
                _ => "Slack API request failed",
            };
            Err(Error::source(message))
        }
    }
}

fn identifier(s: &str) -> bool {
    (2..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn timestamp(s: &str) -> Option<i64> {
    let (seconds, micros) = s.split_once('.')?;
    if micros.len() != 6
        || !seconds
            .bytes()
            .chain(micros.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let value = seconds
        .parse::<i64>()
        .ok()?
        .checked_mul(SECOND)?
        .checked_add(micros.parse::<i64>().ok()?)?;
    (value <= MAX_TIMESTAMP).then_some(value)
}

fn format_timestamp(ts: i64) -> String {
    format!("{}.{:06}", ts / SECOND, ts % SECOND)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    version: u8,
    workspace: String,
    channel: String,
    floor: i64,
    before: Option<i64>,
    highest: Option<i64>,
}

impl Cursor {
    #[cfg(test)]
    fn load(
        raw: Option<&str>,
        workspace: &str,
        channel: &str,
        since: Option<i64>,
    ) -> Result<Self, Error> {
        let mut cursor = raw
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| Error::cursor("Invalid Slack history cursor"))?;
        Self::start(&mut cursor, workspace, channel, since)?;
        Ok(cursor.unwrap())
    }

    fn start<'a>(
        slot: &'a mut Option<Self>,
        workspace: &str,
        channel: &str,
        since: Option<i64>,
    ) -> Result<&'a mut Self, Error> {
        let state = slot.get_or_insert_with(|| Self {
            version: 1,
            workspace: workspace.into(),
            channel: channel.into(),
            floor: since.map_or(0, |ms| (ms * 1_000 - 1).clamp(0, MAX_TIMESTAMP)),
            before: None,
            highest: None,
        });
        state.validate()?;
        if state.workspace != workspace || state.channel != channel {
            return Err(Error::cursor(
                "Slack workspace or channel changed; start a new source",
            ));
        }
        Ok(state)
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        let invalid = || Error::cursor("Invalid Slack history cursor");
        if self.version != 1
            || !(0..=MAX_TIMESTAMP).contains(&self.floor)
            || !self.workspace.starts_with('T')
            || !identifier(&self.workspace)
            || !valid_channel(&self.channel)
        {
            return Err(invalid());
        }
        match (self.before, self.highest) {
            (None, None) => Ok(()),
            (Some(before), Some(highest))
                if self.floor < before && before <= highest && highest <= MAX_TIMESTAMP =>
            {
                Ok(())
            }
            _ => Err(invalid()),
        }
    }

    fn advance(&mut self, ts: i64) {
        // Only the newest message observed in this sweep becomes the next
        // lower bound. New arrivals during descending pagination remain unread.
        self.highest.get_or_insert(ts);
        self.before = Some(ts);
    }

    fn finish(&mut self) {
        if let Some(highest) = self.highest.take() {
            self.floor = highest;
        }
        self.before = None;
    }
}

struct Page<'a> {
    messages: Vec<(i64, &'a Value)>,
    more: bool,
}

impl<'a> Page<'a> {
    fn parse(value: &'a Value, floor: i64, before: Option<i64>) -> Result<Self, Error> {
        let messages = value["messages"].as_array().ok_or_else(invalid_history)?;
        let mut messages = messages
            .iter()
            .map(|entry| {
                let ts = entry["ts"]
                    .as_str()
                    .and_then(timestamp)
                    .ok_or_else(invalid_history)?;
                if ts <= floor || before.is_some_and(|end| ts >= end) {
                    return Err(invalid_history());
                }
                Ok((ts, entry))
            })
            .collect::<Result<Vec<_>, _>>()?;
        messages.sort_unstable_by_key(|(ts, _)| std::cmp::Reverse(*ts));
        let more = value["has_more"].as_bool().unwrap_or(false) || next_cursor(value).is_some();
        if (more && messages.is_empty()) || messages.windows(2).any(|m| m[0].0 == m[1].0) {
            return Err(invalid_history());
        }
        Ok(Self { messages, more })
    }
}

fn next_cursor(value: &Value) -> Option<&str> {
    value["response_metadata"]["next_cursor"]
        .as_str()
        .filter(|s| !s.is_empty())
}

fn invalid_history() -> Error {
    Error::source("Slack returned invalid channel history")
}

fn record(key: &str, ts: i64, entry: &Value) -> Option<Record> {
    if entry["type"].as_str() != Some("message")
        || entry["hidden"].as_bool() == Some(true)
        || matches!(
            entry["subtype"].as_str(),
            Some("message_changed" | "message_deleted")
        )
    {
        return None;
    }
    let text = entry["text"]
        .as_str()
        .filter(|text| !text.trim().is_empty())?;
    let user = entry["user"].as_str().filter(|id| identifier(id));
    let bot = entry["bot_id"].as_str().filter(|id| identifier(id));
    let subtype = entry["subtype"].as_str();
    let (role, sender) = if bot.is_some() || subtype == Some("bot_message") {
        (Role::Agent, bot.or(user))
    } else {
        (Role::Person, Some(user?))
    };
    let at = rfc3339_ms(ts / 1_000);
    let at = format!("{}{:03}Z", &at[..at.len() - 1], ts % 1_000);
    let mut record = Record::message(format!("{key}:{}", format_timestamp(ts)), role, text)
        .thread(key)
        .seq(ts)
        .occurred_at(at)
        .sensitivity(Sensitivity::ThirdParty);
    if let Some(sender) = sender {
        record.participants = Some(vec![sender.into()]);
    }
    if matches!(subtype, Some("thread_broadcast" | "reply_broadcast"))
        && let Some(parent) = entry["thread_ts"].as_str().and_then(timestamp)
        && parent < ts
    {
        record.data = Some(json!({"thread_ts": format_timestamp(parent)}));
    }
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(messages: &[&str], more: bool) -> Value {
        json!({
            "messages": messages.iter().map(|ts| json!({"ts": ts})).collect::<Vec<_>>(),
            "has_more": more,
        })
    }

    fn parse_page<'a>(state: &Cursor, fixture: &'a Value) -> Page<'a> {
        Page::parse(fixture, state.floor, state.before).unwrap()
    }

    #[test]
    fn resumes_with_exclusive_time_bounds_after_partial_pages_and_defers_new_arrivals() {
        let mut state = Cursor::load(None, "T123", "C123", Some(3_000)).unwrap();
        let first = page(&["5.000001", "5.000002"], true);
        let first = parse_page(&state, &first);
        assert!(first.more);
        assert_eq!(first.messages[0].0, timestamp("5.000002").unwrap());
        state.advance(first.messages[0].0);

        let cursor = serde_json::to_string(&state).unwrap();
        let mut state = Cursor::load(Some(&cursor), "T123", "C123", None).unwrap();
        assert_eq!(state.floor, timestamp("2.999999").unwrap());
        assert_eq!(state.before, timestamp("5.000002"));
        // The unconsumed item from the first page is still in bounds. The
        // new arrival is excluded while this sweep continues.
        let second = page(&["5.000001", "4.000000"], true);
        for (ts, _) in parse_page(&state, &second).messages {
            state.advance(ts);
        }
        let third = page(&["3.000000"], false);
        let third = parse_page(&state, &third);
        assert!(!third.more);
        state.advance(third.messages[0].0);
        state.finish();
        assert_eq!(state.floor, timestamp("5.000002").unwrap());
        assert_eq!(state.before, None);

        let arrival = page(&["6.000000"], false);
        let newest = parse_page(&state, &arrival).messages[0].0;
        state.advance(newest);
        state.finish();
        let cursor = serde_json::to_string(&state).unwrap();
        let empty = page(&[], false);
        assert!(!parse_page(&state, &empty).more);
        state.finish();
        assert_eq!(serde_json::to_string(&state).unwrap(), cursor);
    }

    #[test]
    fn cursor_only_continuation_and_invalid_provider_bounds() {
        let response = json!({
            "messages": [{"ts": "7.000000"}],
            "has_more": false,
            "response_metadata": {"next_cursor": "more"}
        });
        assert!(Page::parse(&response, 0, None).unwrap().more);
        assert!(Page::parse(&response, 0, timestamp("7.000000")).is_err());
        assert!(Page::parse(&response, timestamp("7.000000").unwrap(), None).is_err());
        assert!(Page::parse(&page(&["7.000000", "7.000000"], false), 0, None).is_err());
        assert!(Page::parse(&page(&[], true), 0, None).is_err());
    }

    #[test]
    fn binds_cursor_to_workspace_and_channel() {
        let state = Cursor::load(None, "T123", "C123", None).unwrap();
        let prior = serde_json::to_string(&state).unwrap();
        assert_eq!(
            Cursor::load(Some(&prior), "T234", "C123", None)
                .unwrap_err()
                .code,
            "invalid_cursor"
        );
        assert_eq!(
            Cursor::load(Some(&prior), "T123", "C234", None)
                .unwrap_err()
                .code,
            "invalid_cursor"
        );
    }

    #[test]
    fn messages_keep_full_timestamp_precision() {
        let item = json!({
            "type": "message",
            "subtype": "thread_broadcast",
            "user": "U123",
            "thread_ts": "6.001234",
            "text": "The reply",
        });
        let ts = timestamp("7.000123").unwrap();
        let record = record("slack:T123:C123", ts, &item).unwrap();
        assert_eq!(record.key, "slack:T123:C123:7.000123");
        assert_eq!(record.participants, Some(vec!["U123".into()]));
        assert_eq!(record.data, Some(json!({"thread_ts": "6.001234"})));
        assert_eq!(record.seq, Some(ts));
        assert_eq!(
            record.occurred_at.as_deref(),
            Some("1970-01-01T00:00:07.000123Z")
        );
        assert_eq!(record.sensitivity, Some(Sensitivity::ThirdParty));
    }

    #[test]
    fn prefers_bot_identity_for_bot_messages() {
        let item = json!({
            "type": "message",
            "subtype": "bot_message",
            "bot_id": "B123",
            "user": "U123",
            "text": "Automated update",
        });
        let record = record("slack:T123:C123", timestamp("7.000001").unwrap(), &item).unwrap();
        assert_eq!(record.role, Some(Role::Agent));
        assert_eq!(record.participants, Some(vec!["B123".into()]));
    }
}
