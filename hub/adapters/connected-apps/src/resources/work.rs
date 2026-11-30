use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use timneh_adapter_kit::{Error, Kind, time};

use super::Snapshot;
use crate::http;

pub(super) const KINDS: &[&str] = &[
    "github-issue",
    "github-pull-request",
    "notion-page",
    "discord-message",
    "figma-node",
    "linear-issue",
    "facebook-page-post",
    "granola-note",
    "lark-mail",
];

pub(super) fn validate(kind: &str, id: &str, credential: &Value) -> Result<(), Error> {
    Request::for_resource(kind, id, credential).map(|_| ())
}

pub(super) fn fetch(kind: &str, id: &str, credential: &Value) -> Result<Snapshot, Error> {
    let request = Request::for_resource(kind, id, credential)?;
    let response = match &request.body {
        Some(body) => http::post_json(&request.url, &request.headers(), body),
        None => http::get_headers(&request.url, &request.headers(), &request.query()),
    }
    .map_err(|e| Error::source(e.to_string()))?;
    parse(kind, id, &response)
}

struct Request {
    url: String,
    headers: Vec<(&'static str, String)>,
    query: Vec<(&'static str, String)>,
    body: Option<Value>,
}

impl Request {
    fn for_resource(kind: &str, id: &str, credential: &Value) -> Result<Self, Error> {
        let mut query = Vec::new();
        let mut headers = Vec::new();
        let mut body = None;
        let token_field = if kind == "lark-mail" {
            "user_access_token"
        } else {
            "token"
        };
        let token = field(credential, token_field)
            .filter(|token| token.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| Error::config("The credential file is missing a valid token"))?;
        let mut authorization = format!("Bearer {token}");

        let url = match kind {
            "github-issue" | "github-pull-request" => {
                let [owner, repo, number] = parts(id, '/')?;
                if !safe_segment(owner, b"-")
                    || !safe_segment(repo, b"-_.")
                    || !positive_number(number)
                {
                    return Err(invalid_id());
                }
                let noun = if kind == "github-issue" {
                    "issues"
                } else {
                    "pulls"
                };
                headers.push(("Accept", "application/vnd.github+json".into()));
                headers.push(("User-Agent", "Timneh".into()));
                format!("https://api.github.com/repos/{owner}/{repo}/{noun}/{number}")
            }
            "notion-page" => {
                if !uuid(id) {
                    return Err(invalid_id());
                }
                query.push(("markdown_version", "v2".into()));
                headers.push(("Notion-Version", "2026-03-11".into()));
                format!("https://api.notion.com/v1/pages/{id}/markdown")
            }
            "discord-message" => {
                let [channel, message] = parts(id, '/')?;
                if !positive_number(channel) || !positive_number(message) {
                    return Err(invalid_id());
                }
                authorization = format!("Bot {token}");
                format!("https://discord.com/api/v10/channels/{channel}/messages/{message}")
            }
            "figma-node" => {
                let [file, node] = parts(id, '/')?;
                if !safe_segment(file, b"-_") || !safe_segment(node, b":-;") {
                    return Err(invalid_id());
                }
                // The URL copies node IDs using a hyphen as the component delimiter.
                query.push(("ids", node.replace('-', ":")));
                query.push(("depth", "1".into()));
                headers.push(("X-Figma-Token", token.into()));
                authorization.clear();
                format!("https://api.figma.com/v1/files/{file}/nodes")
            }
            "linear-issue" => {
                if !safe_segment(id, b"-_") {
                    return Err(invalid_id());
                }
                if credential.get("auth").is_some() {
                    match credential["auth"].as_str() {
                        Some("oauth") => {}
                        Some("api_key") => authorization = token.into(),
                        _ => return Err(Error::config("Linear auth must be oauth or api_key")),
                    }
                } else {
                    authorization = token.into();
                }
                body = Some(json!({
                    "query": "query SelectedIssue($id: String!) { issue(id: $id) { id identifier title description createdAt updatedAt state { name } } }",
                    "variables": {"id": id},
                }));
                "https://api.linear.app/graphql".into()
            }
            "facebook-page-post" => {
                let [page, post] = parts(id, '_')?;
                if !positive_number(page) || !positive_number(post) {
                    return Err(invalid_id());
                }
                query.push((
                    "fields",
                    "id,message,story,created_time,updated_time,is_published".into(),
                ));
                format!("https://graph.facebook.com/v24.0/{id}")
            }
            "granola-note" => {
                if !id
                    .strip_prefix("not_")
                    .is_some_and(|id| safe_segment(id, b""))
                {
                    return Err(invalid_id());
                }
                format!("https://public-api.granola.ai/v1/notes/{id}")
            }
            "lark-mail" => {
                let [region, mailbox, message] = parts(id, '/')?;
                if !mailbox.split_once('@').is_some_and(|(local, domain)| {
                    safe_segment(local, b"-_.+") && safe_segment(domain, b"-.")
                }) || !safe_segment(message, b"-_=")
                {
                    return Err(invalid_id());
                }
                let host = match region {
                    "lark" => "open.larksuite.com",
                    "feishu" => "open.feishu.cn",
                    _ => return Err(invalid_id()),
                };
                query.push(("format", "plain_text_full".into()));
                let mailbox = mailbox.replace('@', "%40").replace('+', "%2B");
                let message = message.replace('=', "%3D");
                format!(
                    "https://{host}/open-apis/mail/v1/user_mailboxes/{mailbox}/messages/{message}"
                )
            }
            _ => return Err(Error::config("Unknown work resource kind")),
        };
        if !authorization.is_empty() {
            headers.push(("Authorization", authorization));
        }
        Ok(Self {
            url,
            headers,
            query,
            body,
        })
    }

    fn headers(&self) -> Vec<(&str, &str)> {
        self.headers
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect()
    }

    fn query(&self) -> Vec<(&str, &str)> {
        self.query
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect()
    }
}

fn parts<const N: usize>(id: &str, delimiter: char) -> Result<[&str; N], Error> {
    let values = id.split(delimiter).collect::<Vec<_>>();
    values.try_into().map_err(|_| invalid_id())
}

fn safe_segment(value: &str, extra: &[u8]) -> bool {
    (1..=256).contains(&value.len())
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn positive_number(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|number| number > 0)
}

fn uuid(value: &str) -> bool {
    match value.len() {
        32 => value.bytes().all(|b| b.is_ascii_hexdigit()),
        36 => value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        }),
        _ => false,
    }
}

fn invalid_id() -> Error {
    Error::config("The selected work resource ID has an invalid format")
}

fn invalid_content() -> Error {
    Error::source(
        "The selected work resource has no readable content or returned an invalid response",
    )
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .filter(|text| !text.trim().is_empty())
}

fn content(title: Option<&str>, body: Option<&str>) -> Result<String, Error> {
    let text = match (title, body) {
        (Some(title), Some(body)) => format!("{title}\n\n{body}"),
        (Some(one), None) | (None, Some(one)) => one.to_owned(),
        (None, None) => return Err(invalid_content()),
    };
    Ok(text.replace('\0', ""))
}

fn metadata(name: &str, value: Option<&str>) -> Option<Value> {
    value.map(
        |value| json!({name: value.chars().filter(|c| *c != '\0').take(512).collect::<String>()}),
    )
}

fn timestamp(value: &Value, key: &str) -> Option<String> {
    let raw = field(value, key)?;
    if let Some(parsed) = time::normalize(raw) {
        return Some(parsed);
    }
    // Meta uses offsets like +0000, without the RFC 3339 colon.
    let (date, zone) = raw.split_at_checked(raw.len().checked_sub(5)?)?;
    let (hours, minutes) = zone.split_at_checked(3)?;
    time::normalize(&format!("{date}{hours}:{minutes}"))
}

fn parse(kind: &str, id: &str, value: &Value) -> Result<Snapshot, Error> {
    let mut snapshot = match kind {
        "github-issue" | "github-pull-request" => github(kind, id, value)?,
        "notion-page" => notion(id, value)?,
        "discord-message" => discord(id, value)?,
        "figma-node" => figma(id, value)?,
        "linear-issue" => linear(value)?,
        "facebook-page-post" => facebook(id, value)?,
        "granola-note" => granola(id, value)?,
        "lark-mail" => lark(id, value)?,
        _ => return Err(Error::config("Unknown work resource kind")),
    };
    if let Some((offset, _)) = snapshot
        .text
        .char_indices()
        .nth(timneh_adapter_kit::MAX_TEXT_CHARS + 1)
    {
        // Leave one character for the kit to mark the recorded text truncated.
        snapshot.text.truncate(offset);
    }
    if snapshot.text.trim().is_empty() {
        return Err(invalid_content());
    }
    Ok(snapshot)
}

fn github(kind: &str, id: &str, value: &Value) -> Result<Snapshot, Error> {
    let [_, _, number] = parts(id, '/')?;
    if value["number"].as_u64() != number.parse::<u64>().ok()
        || (kind == "github-issue" && value.get("pull_request").is_some())
    {
        return Err(invalid_content());
    }
    let identity = value["id"].as_u64().ok_or_else(invalid_content)?;
    let text = content(field(value, "title"), field(value, "body"))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.account = Some(identity.to_string());
    snapshot.occurred_at = timestamp(value, "created_at");
    snapshot.revision = timestamp(value, "updated_at");
    snapshot.data = metadata("state", field(value, "state"));
    Ok(snapshot)
}

fn notion(id: &str, value: &Value) -> Result<Snapshot, Error> {
    let matches = field(value, "id").is_some_and(|actual| {
        actual
            .replace('-', "")
            .eq_ignore_ascii_case(&id.replace('-', ""))
    });
    if value["object"] != "page_markdown" || !matches {
        return Err(invalid_content());
    }
    let markdown = field(value, "markdown").ok_or_else(invalid_content)?;
    let text = content(None, Some(&scrub_notion_links(markdown)))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    if value["truncated"] == true {
        snapshot.data = Some(json!({"provider_truncated": true}));
    }
    Ok(snapshot)
}

fn scrub_notion_links(markdown: &str) -> String {
    let mut clean = String::new();
    let mut rest = markdown;
    while let Some(start) = rest.find("https://") {
        clean.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | '>' | '"' | '\''))
            .unwrap_or(rest.len());
        let url = &rest[..end];
        let low = url.to_ascii_lowercase();
        if low.starts_with("https://secure.notion-static.com/")
            || low.contains(".notion-static.com/")
            || low.starts_with("https://prod-files-secure.")
            || low.starts_with("https://www.notion.so/signed/")
            || low.contains("x-amz-signature=")
            || low.contains("x-goog-signature=")
        {
            clean.push_str("[file link omitted]");
        } else {
            clean.push_str(url);
        }
        rest = &rest[end..];
    }
    clean.push_str(rest);
    clean
}

fn discord(id: &str, value: &Value) -> Result<Snapshot, Error> {
    let [channel, message] = parts(id, '/')?;
    if value["id"] != message || value["channel_id"] != channel {
        return Err(invalid_content());
    }
    let text = content(None, field(value, "content"))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.occurred_at = timestamp(value, "timestamp");
    snapshot.revision = timestamp(value, "edited_timestamp");
    Ok(snapshot)
}

fn figma(id: &str, value: &Value) -> Result<Snapshot, Error> {
    let [_, node] = parts(id, '/')?;
    let node = node.replace('-', ":");
    let document = &value["nodes"][node.as_str()]["document"];
    if document["id"] != node.as_str() {
        return Err(invalid_content());
    }
    let name = field(document, "name").ok_or_else(invalid_content)?;
    let text = content(Some(name), field(document, "characters"))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.data = metadata("node_type", field(document, "type"));
    Ok(snapshot)
}

fn linear(value: &Value) -> Result<Snapshot, Error> {
    if value
        .get("errors")
        .is_some_and(|errors| !errors.as_array().is_some_and(Vec::is_empty))
    {
        return Err(invalid_content());
    }
    let issue = &value["data"]["issue"];
    let identity = field(issue, "id").ok_or_else(invalid_content)?;
    let text = content(field(issue, "title"), field(issue, "description"))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.account = Some(identity.into());
    snapshot.occurred_at = timestamp(issue, "createdAt");
    snapshot.revision = timestamp(issue, "updatedAt");
    snapshot.data = metadata("state", field(&issue["state"], "name"));
    Ok(snapshot)
}

fn facebook(id: &str, value: &Value) -> Result<Snapshot, Error> {
    if value["id"] != id || value["is_published"] != true {
        return Err(invalid_content());
    }
    let text = content(
        None,
        field(value, "message").or_else(|| field(value, "story")),
    )?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.occurred_at = timestamp(value, "created_time");
    snapshot.revision = timestamp(value, "updated_time");
    Ok(snapshot)
}

fn granola(id: &str, value: &Value) -> Result<Snapshot, Error> {
    if value["id"] != id {
        return Err(invalid_content());
    }
    let summary = field(value, "summary_text").ok_or_else(invalid_content)?;
    let text = content(field(value, "title"), Some(summary))?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.occurred_at = timestamp(value, "created_at");
    snapshot.revision = timestamp(value, "updated_at");
    Ok(snapshot)
}

fn lark(id: &str, value: &Value) -> Result<Snapshot, Error> {
    let [_, _, id] = parts(id, '/')?;
    let message = &value["data"]["message"];
    if value["code"] != 0 || message["message_id"] != id {
        return Err(invalid_content());
    }
    let encoded = field(message, "body_plain_text").or_else(|| field(message, "body_preview"));
    let body = encoded
        .map(|encoded| {
            URL_SAFE_NO_PAD
                .decode(encoded)
                .or_else(|_| URL_SAFE.decode(encoded))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|_| invalid_content())
        })
        .transpose()?;
    let text = content(field(message, "subject"), body.as_deref())?;
    let mut snapshot = Snapshot::new(Kind::Document, text);
    snapshot.occurred_at = field(message, "internal_date")
        .and_then(|value| value.parse::<i64>().ok())
        .map(time::rfc3339_ms)
        .and_then(|value| time::normalize(&value));
    Ok(snapshot)
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
