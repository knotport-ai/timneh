use std::collections::BTreeSet;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use timneh_adapter_kit::{Error, Record, Role, Sensitivity, StartedBy, Thread, hash, log, time};

use crate::{Batch, credentials, http};

const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
pub(crate) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// What a collection error says when Google no longer accepts the saved
/// sign-in. The owner fixes it by signing in again.
pub(crate) const SIGN_IN_EXPIRED: &str = "Gmail sign-in expired or was revoked; sign in again";
const PAGE_SIZE: &str = "25";
const STEP_SIZE: usize = 25;
const MAX_RETRIES: u32 = 4;
const PROFILE_FIELDS: &[(&str, &str)] = &[("fields", "emailAddress,historyId")];

struct Config {
    credential_file: String,
    label_id: String,
}

impl Config {
    fn new(label_id: &str, credential_file: &str) -> Self {
        Self {
            label_id: label_id.into(),
            credential_file: credential_file.into(),
        }
    }

    fn includes_spam_trash(&self) -> bool {
        matches!(self.label_id.as_str(), "SPAM" | "TRASH")
    }

    fn matches(&self, message: &Value) -> Result<bool, Error> {
        let labels = items(message, "labelIds")?;
        let has = |label: &str| labels.iter().any(|value| value.as_str() == Some(label));
        Ok(has(&self.label_id) && (self.includes_spam_trash() || !(has("SPAM") || has("TRASH"))))
    }
}

struct Api {
    access_token: String,
}

trait Mailbox {
    fn get(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Value, http::HttpError>;

    fn wait(&mut self, delay: Duration) {
        std::thread::sleep(delay);
    }
}

enum RequestError {
    Failed(http::HttpError),
    Deadline(http::HttpError),
}

impl RequestError {
    fn source(self) -> Error {
        match self {
            Self::Failed(error) | Self::Deadline(error) => source_error(error),
        }
    }
}

fn retry_get(
    api: &mut impl Mailbox,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Value, RequestError> {
    let mut retries = 0;
    loop {
        let error = match api.get(path, query) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if error.status.is_none()
            && !error.too_large()
            && http::remaining_time() == Some(Duration::ZERO)
        {
            return Err(RequestError::Deadline(error));
        }
        let rate_limited = match error.status {
            Some(429) => true,
            Some(403) => matches!(
                error.reason.as_deref(),
                Some("rateLimitExceeded" | "userRateLimitExceeded")
            ),
            _ => false,
        };
        if !rate_limited {
            return Err(RequestError::Failed(error));
        }
        if retries == MAX_RETRIES {
            log(format!(
                "Gmail rate limit persisted after {retries} retries: {error}"
            ));
            http::finish_deadline();
            return Err(RequestError::Deadline(error));
        }

        let backoff = Duration::from_secs(1 << retries);
        let delay = backoff.max(error.retry_after.unwrap_or_default());
        let remaining = http::remaining_time().unwrap_or(Duration::from_secs(35));
        if delay >= remaining {
            http::finish_deadline();
            return Err(RequestError::Deadline(error));
        }
        api.wait(delay);
        if http::remaining_time().is_some_and(|remaining| remaining.is_zero()) {
            return Err(RequestError::Deadline(error));
        }
        retries += 1;
    }
}

impl Api {
    fn open(config: &Config) -> Result<Self, Error> {
        let credential = oauth_credential(&config.credential_file)?;
        let field = |name| credential[name].as_str().unwrap_or_default();
        let response = http::form(
            TOKEN_URL,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", field("client_id")),
                ("client_secret", field("client_secret")),
                ("refresh_token", field("refresh_token")),
            ],
        )
        .map_err(|error| match error.status {
            // Google answers an expired, revoked or foreign refresh token
            // with 400 and an unknown or deleted client with 401.
            Some(400 | 401) => Error::config(SIGN_IN_EXPIRED),
            _ => source_error(error),
        })?;
        let access_token = string(&response, "access_token")
            .ok_or_else(malformed)?
            .to_owned();
        Ok(Self { access_token })
    }
}

fn oauth_credential(credential_file: &str) -> Result<Value, Error> {
    let credential = credentials(credential_file).map_err(Error::config)?;
    if credential.get("type").is_some() && credential["type"] != "authorized_user" {
        return Err(Error::config(
            "Gmail credentials must be an authorized-user OAuth file",
        ));
    }
    for field in ["client_id", "client_secret", "refresh_token"] {
        if string(&credential, field).is_none() {
            return Err(Error::config(
                "Gmail credentials must be an authorized-user OAuth file",
            ));
        }
    }
    Ok(credential)
}

pub(super) fn check_local(credential_file: &str) -> Result<(), Error> {
    oauth_credential(credential_file).map(drop)
}

impl Mailbox for Api {
    fn get(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Value, http::HttpError> {
        http::get(&format!("{API}/{path}"), &self.access_token, query)
    }
}

fn source_error(error: http::HttpError) -> Error {
    Error::source(format!("Gmail request failed: {error}"))
}

fn malformed() -> Error {
    Error::source("Gmail returned an invalid response")
}

fn string<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str().filter(|text| !text.is_empty())
}

fn items<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], Error> {
    match value.get(field) {
        None => Ok(&[]),
        Some(value) => value.as_array().map(Vec::as_slice).ok_or_else(malformed),
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn provider_id<'a>(value: &'a Value, field: &str) -> Result<&'a str, Error> {
    string(value, field)
        .filter(|id| valid_id(id))
        .ok_or_else(malformed)
}

fn history_id(value: &Value, field: &str) -> Result<u64, Error> {
    string(value, field)
        .and_then(|id| id.parse::<u64>().ok())
        .filter(|id| *id != 0)
        .ok_or_else(malformed)
}

fn valid_page_token(token: &str) -> bool {
    (1..=4096).contains(&token.len()) && !token.chars().any(char::is_control)
}

fn page_token(value: &Value) -> Result<Option<String>, Error> {
    match value.get("nextPageToken") {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|token| valid_page_token(token))
            .map(|token| Some(token.to_owned()))
            .ok_or_else(malformed),
    }
}

struct Profile {
    mailbox: String,
    head: u64,
}

fn profile(value: &Value) -> Result<Profile, Error> {
    let email = string(value, "emailAddress").ok_or_else(malformed)?;
    Ok(Profile {
        mailbox: hash::hex(email.to_ascii_lowercase().as_bytes()),
        head: history_id(value, "historyId")?,
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    version: u8,
    mailbox: String,
    label: String,
    sync: Sync,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case", tag = "phase")]
enum Sync {
    Backfill {
        anchor: u64,
        page: Option<String>,
        pending: Vec<String>,
    },
    History {
        after: u64,
        offset: usize,
    },
}

impl Cursor {
    #[cfg(test)]
    fn open(input: Option<&str>, profile: &Profile, config: &Config) -> Result<Self, Error> {
        let mut cursor = input
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| Error::cursor("invalid Gmail cursor"))?;
        Self::start(&mut cursor, profile, config)?;
        Ok(cursor.unwrap())
    }

    fn start<'a>(
        slot: &'a mut Option<Self>,
        profile: &Profile,
        config: &Config,
    ) -> Result<&'a mut Self, Error> {
        let cursor = slot.get_or_insert_with(|| Self {
            version: 1,
            mailbox: profile.mailbox.clone(),
            label: config.label_id.clone(),
            sync: Sync::backfill(profile.head),
        });
        cursor.validate()?;
        if cursor.mailbox != profile.mailbox || cursor.label != config.label_id {
            return Err(Error::cursor(
                "Gmail account or label changed; use a fresh source",
            ));
        }
        Ok(cursor)
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        if self.version != 1
            || self.mailbox.len() != 16
            || !self.mailbox.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !valid_id(&self.label)
        {
            return Err(Error::cursor("invalid Gmail cursor"));
        }
        let valid = match &self.sync {
            Sync::Backfill {
                anchor,
                page,
                pending,
            } => {
                *anchor > 0
                    && page.as_ref().is_none_or(|token| valid_page_token(token))
                    && pending.len() <= STEP_SIZE
                    && pending.iter().all(|id| valid_id(id))
            }
            Sync::History { after, .. } => *after > 0,
        };
        if valid {
            Ok(())
        } else {
            Err(Error::cursor("invalid Gmail cursor"))
        }
    }
}

impl Sync {
    fn backfill(anchor: u64) -> Self {
        Self::Backfill {
            anchor,
            page: None,
            pending: Vec::new(),
        }
    }

    fn history(after: u64) -> Self {
        Self::History { after, offset: 0 }
    }
}

struct MessagePage {
    ids: Vec<String>,
    next: Option<String>,
}

fn backfill_page(
    api: &mut impl Mailbox,
    config: &Config,
    page: Option<&str>,
) -> Result<Value, RequestError> {
    let include_spam_trash = if config.includes_spam_trash() {
        "true"
    } else {
        "false"
    };
    let mut query = vec![
        ("labelIds", config.label_id.as_str()),
        ("maxResults", PAGE_SIZE),
        ("includeSpamTrash", include_spam_trash),
        ("fields", "messages(id),nextPageToken"),
    ];
    if let Some(page) = page {
        query.push(("pageToken", page));
    }
    retry_get(api, "messages", &query)
}

fn message_page(value: &Value, page: Option<&str>) -> Result<MessagePage, Error> {
    let ids = items(value, "messages")?
        .iter()
        .map(|message| provider_id(message, "id").map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let next = page_token(value)?;
    if ids.len() > STEP_SIZE || (next.is_some() && next.as_deref() == page) {
        return Err(malformed());
    }
    Ok(MessagePage { ids, next })
}

fn candidate_ids<'a>(change: &'a Value, label: &str) -> Result<BTreeSet<&'a str>, Error> {
    let mut ids = BTreeSet::new();
    for addition in items(change, "messagesAdded")? {
        ids.insert(provider_id(&addition["message"], "id")?);
    }
    for addition in items(change, "labelsAdded")? {
        let labels = items(addition, "labelIds")?;
        if labels.iter().any(|value| value.as_str() == Some(label))
            || labels
                .iter()
                .any(|value| matches!(value.as_str(), Some("SPAM" | "TRASH")))
        {
            ids.insert(provider_id(&addition["message"], "id")?);
        }
    }
    // Leaving spam or trash can make an existing label eligible again.
    for removal in items(change, "labelsRemoved")? {
        if items(removal, "labelIds")?
            .iter()
            .any(|value| matches!(value.as_str(), Some("SPAM" | "TRASH")))
        {
            ids.insert(provider_id(&removal["message"], "id")?);
        }
    }
    for deletion in items(change, "messagesDeleted")? {
        ids.remove(provider_id(&deletion["message"], "id")?);
    }
    Ok(ids)
}

fn history_step(
    batch: &mut impl Batch,
    api: &mut impl Mailbox,
    config: &Config,
    mailbox: &str,
    sync: &mut Sync,
    head: u64,
) -> Result<bool, Error> {
    let Sync::History { after, offset } = *sync else {
        return Err(Error::cursor("expected Gmail history cursor"));
    };
    let mut offset = offset;
    let value = match retry_get(
        api,
        "history",
        &[
            ("startHistoryId", &after.to_string()),
            ("maxResults", PAGE_SIZE),
            (
                "fields",
                "historyId,nextPageToken,history(id,messagesAdded(message(id)),messagesDeleted(message(id)),labelsAdded(message(id),labelIds),labelsRemoved(message(id),labelIds))",
            ),
        ],
    ) {
        Ok(value) => value,
        Err(RequestError::Deadline(_)) => return Ok(true),
        Err(RequestError::Failed(error)) if error.status == Some(404) => {
            *sync = Sync::backfill(head);
            return Ok(true);
        }
        Err(error) => return Err(error.source()),
    };
    let mut last = after;
    let mut work = 0;
    for change in items(&value, "history")? {
        let id = history_id(change, "id")?;
        if id <= last {
            return Err(malformed());
        }
        let ids = candidate_ids(change, &config.label_id)?;
        if offset > ids.len() {
            return Err(malformed());
        }
        for message in ids.into_iter().skip(offset) {
            if !batch.available()
                || work == STEP_SIZE
                || !emit_message(batch, api, config, mailbox, message)?
            {
                return Ok(true);
            }
            offset += 1;
            work += 1;
            *sync = Sync::History {
                after: last,
                offset,
            };
        }
        last = id;
        offset = 0;
        *sync = Sync::history(last);
    }
    if offset != 0 {
        return Err(malformed());
    }
    if page_token(&value)?.is_some() {
        if last == after {
            return Err(malformed());
        }
        return Ok(true);
    }
    let head = history_id(&value, "historyId")?;
    if head < last {
        return Err(malformed());
    }
    *sync = Sync::history(head);
    Ok(false)
}

enum MessageView {
    Labels,
    Full,
    Summary,
}

fn get_message(
    api: &mut impl Mailbox,
    id: &str,
    view: MessageView,
) -> Result<Option<Value>, RequestError> {
    let minimal = [("format", "minimal"), ("fields", "labelIds,sizeEstimate")];
    let full = [("format", "full")];
    // Use a body-free projection of Full so Gmail returns internalDate,
    // threadId and snippet alongside the headers.
    let summary = [
        ("format", "full"),
        (
            "fields",
            "threadId,labelIds,internalDate,snippet,payload(headers)",
        ),
    ];
    let query = match view {
        MessageView::Labels => minimal.as_slice(),
        MessageView::Full => full.as_slice(),
        MessageView::Summary => summary.as_slice(),
    };
    match retry_get(api, &format!("messages/{id}"), query) {
        Ok(value) => Ok(Some(value)),
        Err(RequestError::Failed(error)) if error.status == Some(404) => Ok(None),
        Err(error) => Err(error),
    }
}

fn emit_message(
    batch: &mut impl Batch,
    api: &mut impl Mailbox,
    config: &Config,
    mailbox: &str,
    id: &str,
) -> Result<bool, Error> {
    let metadata = match get_message(api, id, MessageView::Labels) {
        Ok(Some(metadata)) => metadata,
        Ok(None) => return Ok(true),
        Err(RequestError::Deadline(_)) => return Ok(false),
        Err(error) => return Err(error.source()),
    };
    if !config.matches(&metadata)? {
        return Ok(true);
    }
    if !batch.available() {
        return Ok(false);
    }

    // Gmail sizeEstimate is an estimate of message size, not the API JSON.
    // Keep large messages to a snippet before requesting their full tree.
    let large = metadata["sizeEstimate"]
        .as_u64()
        .is_some_and(|size| size >= 12 * 1024 * 1024);
    let full = if large {
        None
    } else {
        Some(get_message(api, id, MessageView::Full))
    };
    let (message, body_omitted) = match full {
        Some(Ok(message)) => (message, false),
        Some(Err(RequestError::Failed(error))) if !error.too_large() => {
            return Err(source_error(error));
        }
        Some(Err(RequestError::Deadline(_))) => return Ok(false),
        _ => match get_message(api, id, MessageView::Summary) {
            Ok(message) => (message, true),
            Err(RequestError::Deadline(_)) => return Ok(false),
            Err(error) => return Err(error.source()),
        },
    };
    let Some(message) = message else {
        return Ok(true);
    };
    if !config.matches(&message)? {
        return Ok(true);
    }

    let (thread, mut record) = message_record(&message, mailbox, id)?;
    if body_omitted {
        let mut data = record.data.take().unwrap_or_else(|| json!({}));
        data["body_omitted"] = json!("message_too_large");
        record = record.data(data);
    }

    batch.write(Some(thread), record)?;
    Ok(true)
}

fn message_record(message: &Value, mailbox: &str, id: &str) -> Result<(Thread, Record), Error> {
    let thread_id = provider_id(message, "threadId")?;
    let key = format!("gmail:{mailbox}:thread:{thread_id}");
    let payload = &message["payload"];
    let subject = header(payload, "Subject");
    let text = plain_text(payload)
        .or_else(|| string(message, "snippet").map(str::to_owned))
        .or_else(|| subject.map(str::to_owned))
        .unwrap_or_else(|| "Email without a text body".into())
        .replace('\0', "");
    let mut thread = Thread::new(&key, StartedBy::Person);
    thread.client = Some("Gmail".into());
    // Subjects can change within a conversation. Keep them on individual messages.
    let mut record = Record::message(format!("gmail:{mailbox}:message:{id}"), Role::Person, text)
        .thread(key)
        .sensitivity(Sensitivity::ThirdParty);
    let timestamp: i64 = string(message, "internalDate")
        .and_then(|value| value.parse().ok())
        .ok_or_else(malformed)?;
    let formatted = time::rfc3339_ms(timestamp);
    if !timneh_adapter_kit::validate::is_rfc3339(&formatted) {
        return Err(malformed());
    }
    record = record.seq(timestamp).occurred_at(formatted);
    let mut fields = serde_json::Map::new();
    for (name, field) in [
        ("Subject", "subject"),
        ("From", "from"),
        ("To", "to"),
        ("Cc", "cc"),
    ] {
        if let Some(value) = header(payload, name) {
            fields.insert(
                field.into(),
                json!(
                    value
                        .chars()
                        .filter(|c| *c != '\0')
                        .take(512)
                        .collect::<String>()
                ),
            );
        }
    }
    if !fields.is_empty() {
        record = record.data(Value::Object(fields));
    }
    Ok((thread, record))
}

fn header<'a>(part: &'a Value, name: &str) -> Option<&'a str> {
    part.get("headers")?.as_array()?.iter().find_map(|header| {
        string(header, "name").filter(|value| value.eq_ignore_ascii_case(name))?;
        string(header, "value")
    })
}

fn plain_text(part: &Value) -> Option<String> {
    if string(part, "filename").is_some()
        || header(part, "Content-Disposition").is_some_and(|value| {
            value
                .trim_start()
                .split(';')
                .next()
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("attachment"))
        })
        || string(&part["body"], "attachmentId").is_some()
    {
        return None;
    }
    let mime = string(part, "mimeType").unwrap_or_default();
    if mime.eq_ignore_ascii_case("text/plain") {
        let data = string(&part["body"], "data")?;
        let bytes = URL_SAFE_NO_PAD
            .decode(data)
            .or_else(|_| URL_SAFE.decode(data))
            .ok()?;
        return Some(String::from_utf8_lossy(&bytes).into_owned())
            .filter(|text| !text.trim().is_empty());
    }
    if !mime.starts_with("multipart/") {
        return None;
    }
    part.get("parts")?.as_array()?.iter().find_map(plain_text)
}

pub(super) fn check(label: &str, credential_file: &str) -> Result<(), Error> {
    let config = Config::new(label, credential_file);
    let mut api = Api::open(&config)?;
    profile(&retry_get(&mut api, "profile", PROFILE_FIELDS).map_err(RequestError::source)?)?;
    retry_get(&mut api, &format!("labels/{label}"), &[("fields", "id")])
        .map_err(RequestError::source)?;
    Ok(())
}

pub(super) fn poll(
    label: &str,
    credential_file: &str,
    slot: &mut Option<Cursor>,
    batch: &mut impl Batch,
) -> Result<bool, Error> {
    let config = Config::new(label, credential_file);
    let mut api = Api::open(&config)?;
    let value = match retry_get(&mut api, "profile", PROFILE_FIELDS) {
        Ok(value) => value,
        Err(RequestError::Deadline(_)) => return Ok(true),
        Err(error) => return Err(error.source()),
    };
    let profile = profile(&value)?;
    let cursor = Cursor::start(slot, &profile, &config)?;
    cursor.step(batch, &mut api, &config, profile.head)
}

impl Cursor {
    fn step(
        &mut self,
        batch: &mut impl Batch,
        api: &mut impl Mailbox,
        config: &Config,
        head: u64,
    ) -> Result<bool, Error> {
        if !batch.available() {
            return Ok(true);
        }
        match &mut self.sync {
            Sync::Backfill {
                anchor,
                page,
                pending,
            } => {
                if pending.is_empty() {
                    let value = match backfill_page(api, config, page.as_deref()) {
                        Ok(value) => value,
                        Err(RequestError::Deadline(_)) => return Ok(true),
                        Err(RequestError::Failed(error))
                            if page.is_some() && matches!(error.status, Some(400 | 404)) =>
                        {
                            self.sync = Sync::backfill(head);
                            return Ok(true);
                        }
                        Err(error) => return Err(error.source()),
                    };
                    let MessagePage { ids, next } = message_page(&value, page.as_deref())?;
                    // A changing Inbox could return different IDs for the same token.
                    *pending = ids;
                    *page = next;
                }
                let mut consumed = 0;
                let result: Result<(), Error> = (|| {
                    for id in pending.iter() {
                        if !batch.available()
                            || !emit_message(batch, api, config, &self.mailbox, id)?
                        {
                            break;
                        }
                        consumed += 1;
                    }
                    Ok(())
                })();
                pending.drain(..consumed);
                result?;
                if pending.is_empty() && page.is_none() {
                    self.sync = Sync::history(*anchor);
                }
                Ok(true)
            }
            Sync::History { .. } => {
                history_step(batch, api, config, &self.mailbox, &mut self.sync, head)
            }
        }
    }
}

#[cfg(test)]
#[path = "gmail_tests.rs"]
mod tests;
