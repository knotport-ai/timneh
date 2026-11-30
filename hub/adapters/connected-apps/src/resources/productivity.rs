use std::borrow::Cow;
use std::fmt::Write as _;

use serde_json::{Value, json};
use timneh_adapter_kit::{Error, Kind, MAX_TEXT_CHARS, validate};

use super::Snapshot;
use crate::http;

pub(super) const KINDS: &[&str] = &[
    "outlook-mail",
    "outlook-calendar",
    "google-calendar",
    "google-drive",
    "google-meet",
    "calendly",
    "canva",
];

const GRAPH: &str = "https://graph.microsoft.com/v1.0/me";
const GOOGLE: &str = "https://www.googleapis.com";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const MEET: &str = "https://meet.googleapis.com/v2/conferenceRecords";
const CALENDLY: &str = "https://api.calendly.com/scheduled_events";
const CANVA: &str = "https://api.canva.com/rest/v1/designs";

pub(super) fn fetch(kind: &str, id: &str, credential: &Value) -> Result<Snapshot, Error> {
    let token = token(kind, credential)?;
    match kind {
        "outlook-mail" | "outlook-calendar" => outlook(kind, id, &token),
        "google-calendar" => google_calendar(id, &token),
        "google-drive" => google_drive(id, &token),
        "google-meet" => {
            let id = id.strip_prefix("conferenceRecords/").unwrap_or(id);
            let url = format!("{MEET}/{}", segment(id)?);
            let result = http::get(&url, &token, &[]).map_err(request_failed)?;
            require_match(&result, "/name", &format!("conferenceRecords/{id}"))?;
            Ok(meet_snapshot(&result))
        }
        "calendly" => {
            let url = format!("{CALENDLY}/{}", segment(id)?);
            let result = http::get(&url, &token, &[]).map_err(request_failed)?;
            let event = &result["resource"];
            require_match(event, "/uri", &format!("{CALENDLY}/{id}"))?;
            Ok(calendly_snapshot(event))
        }
        "canva" => {
            let url = format!("{CANVA}/{}", segment(id)?);
            let result = http::get(&url, &token, &[]).map_err(request_failed)?;
            let design = &result["design"];
            require_match(design, "/id", id)?;
            Ok(canva_snapshot(design))
        }
        _ => Err(Error::config("unknown productivity resource type")),
    }
}

pub(super) fn validate(kind: &str, id: &str, credential: &Value) -> Result<(), Error> {
    match kind {
        "outlook-mail" | "outlook-calendar" => {
            segment(id.strip_prefix("immutable:").unwrap_or(id))?;
        }
        "google-calendar" => {
            google_calendar_url(id)?;
        }
        "google-meet" => {
            segment(id.strip_prefix("conferenceRecords/").unwrap_or(id))?;
        }
        "google-drive" | "calendly" | "canva" => {
            segment(id)?;
        }
        _ => return Err(Error::config("unknown productivity resource type")),
    }
    if access_token(credential).is_none() {
        google_refresh_fields(kind, credential)?;
    }
    Ok(())
}

fn access_token(credential: &Value) -> Option<&str> {
    field(credential, "/token")
        .filter(|s| s.len() <= 8192 && s.bytes().all(|byte| byte.is_ascii_graphic()))
}

fn google_refresh_fields<'a>(
    kind: &str,
    credential: &'a Value,
) -> Result<[(&'static str, &'a str); 4], Error> {
    if !kind.starts_with("google-") || credential["type"] != "authorized_user" {
        return Err(Error::config(
            "credential file requires a provider access token",
        ));
    }
    let required = |path| {
        field(credential, path)
            .ok_or_else(|| Error::config("Google credential file requires authorized-user fields"))
    };
    Ok([
        ("grant_type", "refresh_token"),
        ("client_id", required("/client_id")?),
        ("client_secret", required("/client_secret")?),
        ("refresh_token", required("/refresh_token")?),
    ])
}

fn token<'a>(kind: &str, credential: &'a Value) -> Result<Cow<'a, str>, Error> {
    if let Some(token) = access_token(credential) {
        return Ok(Cow::Borrowed(token));
    }
    let fields = google_refresh_fields(kind, credential)?;
    let result = http::form(GOOGLE_TOKEN, &fields).map_err(request_failed)?;
    field(&result, "/access_token")
        .map(|token| Cow::Owned(token.into()))
        .ok_or_else(|| Error::source("Google did not return an access token"))
}

fn segment(id: &str) -> Result<String, Error> {
    if id.is_empty()
        || id.len() > 1024
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'@' | b'#' | b'=' | b'+')
        })
        || matches!(id, "." | "..")
    {
        return Err(Error::config("provider resource ID is invalid"));
    }
    let mut encoded = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    Ok(encoded)
}

fn request_failed(error: http::HttpError) -> Error {
    let detail = match error.status {
        Some(401 | 403) => "provider denied access to the selected resource",
        Some(404 | 410) => "provider could not find the selected resource",
        Some(429) => "provider rate limit reached",
        _ => "provider could not read the selected resource",
    };
    Error::source(detail)
}

fn field<'a>(object: &'a Value, field: &str) -> Option<&'a str> {
    object
        .pointer(field)?
        .as_str()
        .filter(|s| !s.trim().is_empty())
}

fn require_match(object: &Value, field_name: &str, expected: &str) -> Result<(), Error> {
    if field(object, field_name) == Some(expected) {
        Ok(())
    } else {
        Err(Error::source(
            "provider returned an unexpected resource identity",
        ))
    }
}

fn outlook(kind: &str, id: &str, token: &str) -> Result<Snapshot, Error> {
    let immutable = id.strip_prefix("immutable:");
    let id = immutable.unwrap_or(id);
    let encoded = segment(id)?;
    let mail = kind == "outlook-mail";
    let (collection, select) = if mail {
        (
            "messages",
            "id,subject,body,bodyPreview,from,receivedDateTime,sentDateTime,changeKey,hasAttachments",
        )
    } else {
        (
            "events",
            "id,subject,bodyPreview,start,end,location,organizer,isAllDay,isCancelled,changeKey",
        )
    };
    let prefer = match (mail, immutable.is_some()) {
        (true, true) => "outlook.body-content-type=\"text\", IdType=\"ImmutableId\"",
        (true, false) => "outlook.body-content-type=\"text\"",
        (false, true) => "outlook.timezone=\"UTC\", IdType=\"ImmutableId\"",
        (false, false) => "outlook.timezone=\"UTC\"",
    };
    let url = format!("{GRAPH}/{collection}/{encoded}");
    let result = http::get_headers(
        &url,
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Prefer", prefer),
        ],
        &[("$select", select)],
    )
    .map_err(request_failed)?;
    require_match(&result, "/id", id)?;
    Ok(if mail {
        outlook_mail_snapshot(&result)
    } else {
        outlook_event_snapshot(&result)
    })
}

fn snapshot(kind: Kind, title: &str, body: Option<&str>) -> Snapshot {
    let mut text = bounded_text(title, 1024);
    if let Some(body) = body.filter(|text| !text.trim().is_empty()) {
        text.push_str("\n\n");
        let remaining = MAX_TEXT_CHARS - text.chars().count();
        text.push_str(&bounded_text(body, remaining));
    }
    Snapshot::new(kind, text)
}

fn bounded_text(text: &str, max_chars: usize) -> String {
    const TRUNCATED: &str = " [truncated]";
    if text.char_indices().nth(max_chars).is_none() {
        return text.to_owned();
    }
    let keep = max_chars - TRUNCATED.len();
    let end = text
        .char_indices()
        .nth(keep)
        .map_or(text.len(), |(idx, _)| idx);
    format!("{}{TRUNCATED}", &text[..end])
}

fn outlook_mail_snapshot(message: &Value) -> Snapshot {
    let title = field(message, "/subject").unwrap_or("Outlook message");
    let body = field(message, "/body/contentType")
        .filter(|s| s.eq_ignore_ascii_case("text"))
        .and_then(|_| field(message, "/body/content"))
        .or_else(|| field(message, "/bodyPreview"));
    let mut snapshot = snapshot(Kind::Document, title, body);
    snapshot.revision = field(message, "/changeKey").map(str::to_owned);
    snapshot.occurred_at = field(message, "/receivedDateTime")
        .or_else(|| field(message, "/sentDateTime"))
        .map(str::to_owned);
    snapshot.data = Some(json!({
        "from": field(message, "/from/emailAddress/address"),
        "has_attachments": message["hasAttachments"].as_bool()
    }));
    snapshot
}

fn graph_utc(event: &Value, property: &str) -> Option<String> {
    let part = event.get(property)?;
    if field(part, "/timeZone") != Some("UTC") {
        return None;
    }
    let datetime = field(part, "/dateTime")?;
    let utc = format!("{datetime}Z");
    validate::is_rfc3339(&utc).then_some(utc)
}

fn outlook_event_snapshot(event: &Value) -> Snapshot {
    let title = field(event, "/subject").unwrap_or("Outlook event");
    let mut snapshot = snapshot(Kind::Event, title, field(event, "/bodyPreview"));
    snapshot.revision = field(event, "/changeKey").map(str::to_owned);
    snapshot.occurred_at = graph_utc(event, "start");
    snapshot.ends_at = graph_utc(event, "end");
    snapshot.data = Some(json!({
        "all_day": event["isAllDay"].as_bool(),
        "cancelled": event["isCancelled"].as_bool(),
        "location": field(event, "/location/displayName"),
        "organizer": field(event, "/organizer/emailAddress/address")
    }));
    snapshot
}

fn google_calendar_url(id: &str) -> Result<(String, &str), Error> {
    let (calendar, event) = id
        .split_once('/')
        .filter(|(calendar, event)| *calendar != "primary" && !event.contains('/'))
        .ok_or_else(|| {
            Error::config("Google Calendar requires the actual calendar ID and event ID")
        })?;
    let url = format!(
        "{GOOGLE}/calendar/v3/calendars/{}/events/{}",
        segment(calendar)?,
        segment(event)?
    );
    Ok((url, event))
}

fn google_calendar(id: &str, token: &str) -> Result<Snapshot, Error> {
    let (url, event) = google_calendar_url(id)?;
    let result = http::get(
        &url,
        token,
        &[
            (
                "fields",
                "id,etag,summary,description,status,start,end,location",
            ),
            ("timeZone", "UTC"),
        ],
    )
    .map_err(request_failed)?;
    require_match(&result, "/id", event)?;
    Ok(google_calendar_snapshot(&result))
}

fn google_calendar_snapshot(event: &Value) -> Snapshot {
    let title = field(event, "/summary").unwrap_or("Google Calendar event");
    // A Google Calendar description can contain raw HTML. Retain plain
    // descriptions without copying markup and embedded link attributes.
    let description =
        field(event, "/description").filter(|text| !text.contains('<') || !text.contains('>'));
    let mut snapshot = snapshot(Kind::Event, title, description);
    snapshot.revision = field(event, "/etag").map(str::to_owned);
    snapshot.occurred_at = field(event, "/start/dateTime")
        .filter(|value| validate::is_rfc3339(value))
        .map(str::to_owned);
    snapshot.ends_at = field(event, "/end/dateTime")
        .filter(|value| validate::is_rfc3339(value))
        .map(str::to_owned);
    snapshot.data = Some(json!({
        "status": field(event, "/status"),
        "location": field(event, "/location"),
        "start_date": field(event, "/start/date"),
        "end_date_exclusive": field(event, "/end/date"),
        "start_time_zone": field(event, "/start/timeZone"),
        "end_time_zone": field(event, "/end/timeZone"),
    }));
    snapshot
}

fn google_drive(id: &str, token: &str) -> Result<Snapshot, Error> {
    let url = format!("{GOOGLE}/drive/v3/files/{}", segment(id)?);
    let fields =
        "id,name,mimeType,version,modifiedTime,description,trashed,capabilities(canDownload)";
    let result = http::get(
        &url,
        token,
        &[("fields", fields), ("supportsAllDrives", "true")],
    )
    .map_err(request_failed)?;
    require_match(&result, "/id", id)?;
    let mut contents = None;
    if field(&result, "/mimeType") == Some("application/vnd.google-apps.document")
        && result["trashed"] != true
        && result["capabilities"]["canDownload"] != false
    {
        let bytes = http::get_text(
            &format!("{url}/export"),
            token,
            &[("mimeType", "text/plain")],
        )
        .map_err(request_failed)?;
        contents = Some(bytes);
    }
    Ok(drive_snapshot(&result, contents.as_deref()))
}

fn drive_snapshot(file: &Value, contents: Option<&str>) -> Snapshot {
    let title = field(file, "/name").unwrap_or("Google Drive file");
    let body = contents.or_else(|| field(file, "/description"));
    let mut snapshot = snapshot(Kind::Document, title, body);
    snapshot.revision = field(file, "/version").map(str::to_owned);
    snapshot.occurred_at = field(file, "/modifiedTime").map(str::to_owned);
    snapshot.data = Some(json!({
        "mime_type": field(file, "/mimeType"),
        "trashed": file["trashed"].as_bool(),
        "text_export": contents.is_some()
    }));
    snapshot
}

fn meet_snapshot(meeting: &Value) -> Snapshot {
    let mut snapshot = snapshot(Kind::Event, "Google Meet conference", None);
    snapshot.occurred_at = field(meeting, "/startTime").map(str::to_owned);
    snapshot.ends_at = field(meeting, "/endTime").map(str::to_owned);
    snapshot.data = Some(json!({
        "space": field(meeting, "/space"),
        "expires_at": field(meeting, "/expireTime")
    }));
    snapshot
}

fn calendly_snapshot(event: &Value) -> Snapshot {
    let title = field(event, "/name").unwrap_or("Calendly event");
    let mut snapshot = snapshot(Kind::Event, title, None);
    snapshot.revision = field(event, "/updated_at").map(str::to_owned);
    snapshot.occurred_at = field(event, "/start_time").map(str::to_owned);
    snapshot.ends_at = field(event, "/end_time").map(str::to_owned);
    snapshot.data = Some(json!({
        "status": field(event, "/status"),
        "location_type": field(event, "/location/type")
    }));
    snapshot
}

fn canva_snapshot(design: &Value) -> Snapshot {
    let title = field(design, "/title").unwrap_or("Canva design");
    let mut snapshot = snapshot(Kind::Document, title, None);
    snapshot.revision = design["updated_at"]
        .as_u64()
        .map(|number| number.to_string());
    snapshot.data = Some(json!({
        "created_at_unix": design["created_at"].as_u64(),
        "updated_at_unix": design["updated_at"].as_u64(),
        "page_count": design["page_count"].as_u64()
    }));
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_identifiers_stay_in_one_path_segment() {
        assert_eq!(
            segment("name#event@example.com+id=").unwrap(),
            "name%23event%40example.com%2Bid%3D"
        );
        for bad in [
            "",
            ".",
            "..",
            "with space",
            "line\nbreak",
            "a/b",
            "a%2Fb",
            "a?key",
        ] {
            assert!(segment(bad).is_err());
        }
        assert!(require_match(&json!({"id": "different"}), "/id", "selected").is_err());
    }

    #[test]
    fn validates_selection_and_authorization_without_requests() {
        let bearer = json!({"token": "fixture"});
        assert!(validate("outlook-mail", "immutable:AAMkExample=", &bearer).is_ok());
        assert!(validate("google-meet", "conferenceRecords/example", &bearer).is_ok());
        assert!(validate("google-calendar", "primary/example", &bearer).is_err());
        let (url, _) = google_calendar_url("calendar@example.com/example").unwrap();
        assert_eq!(
            url,
            "https://www.googleapis.com/calendar/v3/calendars/calendar%40example.com/events/example"
        );
        let google = json!({
            "type": "authorized_user",
            "client_id": "fixture-client",
            "client_secret": "fixture-secret",
            "refresh_token": "fixture-refresh"
        });
        assert!(validate("google-drive", "file-id", &google).is_ok());
        assert!(validate("calendly", "event-id", &google).is_err());
    }

    #[test]
    fn outlook_reads_text_and_keeps_out_calendar_html() {
        let mail = outlook_mail_snapshot(&json!({
            "subject": "Release schedule",
            "body": {"contentType": "text", "content": "Please review Monday's release."},
            "bodyPreview": "Please review",
            "from": {"emailAddress": {"address": "sender@example.com"}},
            "receivedDateTime": "2026-07-08T09:45:00Z",
            "hasAttachments": true,
            "changeKey": "mail-change"
        }));
        assert_eq!(mail.kind, Kind::Document);
        assert_eq!(
            mail.text,
            "Release schedule\n\nPlease review Monday's release."
        );
        assert_eq!(mail.occurred_at.as_deref(), Some("2026-07-08T09:45:00Z"));
        assert_eq!(mail.data.unwrap()["has_attachments"], true);
        let event = outlook_event_snapshot(&json!({
            "subject": "Planning",
            "body": {"contentType": "html", "content": "<a href='private'>Join</a>"},
            "bodyPreview": "Bring estimates",
            "start": {"dateTime": "2026-07-08T09:45:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2026-07-08T10:45:00.0000000", "timeZone": "UTC"},
            "location": {"displayName": "Office"},
            "isCancelled": false
        }));
        assert_eq!(event.kind, Kind::Event);
        assert_eq!(event.text, "Planning\n\nBring estimates");
        assert_eq!(
            event.occurred_at.as_deref(),
            Some("2026-07-08T09:45:00.0000000Z")
        );
        assert_eq!(
            event.ends_at.as_deref(),
            Some("2026-07-08T10:45:00.0000000Z")
        );
        assert_eq!(event.data.unwrap()["location"], "Office");
    }

    #[test]
    fn google_calendar_keeps_dates_and_offsets() {
        let all_day = google_calendar_snapshot(&json!({
            "summary": "Office closed",
            "description": "Public holiday",
            "start": {"date": "2026-07-08"},
            "end": {"date": "2026-07-09"},
            "status": "confirmed"
        }));
        assert!(all_day.occurred_at.is_none());
        assert_eq!(all_day.text, "Office closed\n\nPublic holiday");
        assert_eq!(all_day.data.unwrap()["end_date_exclusive"], "2026-07-09");
        let timed = google_calendar_snapshot(&json!({
            "description": "<a href='private'>Join</a>",
            "start": {"dateTime": "2026-07-08T08:45:00-07:00"},
            "end": {"dateTime": "2026-07-08T09:45:00-07:00"},
            "hangoutLink": "https://meet.google.com/example"
        }));
        assert_eq!(
            timed.occurred_at.as_deref(),
            Some("2026-07-08T08:45:00-07:00")
        );
        assert_eq!(timed.text, "Google Calendar event");
        assert!(!timed.data.unwrap().to_string().contains("hangoutLink"));
    }

    #[test]
    fn drive_keeps_selected_text_and_bounds_length() {
        let file = json!({
            "name": "Agenda",
            "mimeType": "application/vnd.google-apps.document",
            "modifiedTime": "2026-07-08T09:45:00.000Z",
            "version": "7",
            "webContentLink": "https://example.com/download"
        });
        let doc = drive_snapshot(&file, Some("Review tasks"));
        assert_eq!(doc.text, "Agenda\n\nReview tasks");
        assert_eq!(doc.revision.as_deref(), Some("7"));
        assert_eq!(doc.data.unwrap()["text_export"], true);
        let long = drive_snapshot(&file, Some(&"\u{00E9}".repeat(MAX_TEXT_CHARS + 1)));
        assert_eq!(long.text.chars().count(), MAX_TEXT_CHARS);
        assert!(long.text.ends_with("\u{00E9} [truncated]"));
        let sheet = drive_snapshot(
            &json!({
                "name": "Tracker",
                "mimeType": "application/vnd.google-apps.spreadsheet",
                "description": "Task list"
            }),
            None,
        );
        assert_eq!(sheet.text, "Tracker\n\nTask list");
        assert_eq!(sheet.data.unwrap()["text_export"], false);
    }

    #[test]
    fn meet_keeps_conference_bounds() {
        let result = meet_snapshot(&json!({
            "name": "conferenceRecords/example",
            "startTime": "2026-07-08T09:45:00Z",
            "endTime": "2026-07-08T10:45:00Z",
            "expireTime": "2026-08-07T10:45:00Z",
            "space": "spaces/example"
        }));
        assert_eq!(result.kind, Kind::Event);
        assert_eq!(result.ends_at.as_deref(), Some("2026-07-08T10:45:00Z"));
        assert_eq!(result.data.unwrap()["space"], "spaces/example");
    }

    #[test]
    fn calendly_and_canva_drop_links_and_guests() {
        let event = calendly_snapshot(&json!({
            "name": "Reviews",
            "start_time": "2026-07-08T09:45:00.000000Z",
            "end_time": "2026-07-08T10:45:00.000000Z",
            "updated_at": "2026-07-07T10:45:00.000000Z",
            "status": "active",
            "location": {"type": "zoom", "join_url": "https://example.com/private"},
            "event_guests": [{"email": "guest@example.com"}]
        }));
        assert_eq!(event.text, "Reviews");
        assert_eq!(
            event.data.unwrap(),
            json!({"status": "active", "location_type": "zoom"})
        );
        let design = canva_snapshot(&json!({
            "id": "DAGExample",
            "title": "Planning deck",
            "urls": {"edit_url": "https://example.com/private"},
            "thumbnail": {"url": "https://example.com/private-thumbnail"},
            "created_at": 1716990000,
            "updated_at": 1716993600,
            "page_count": 3
        }));
        assert_eq!(design.revision.as_deref(), Some("1716993600"));
        assert_eq!(design.text, "Planning deck");
        assert_eq!(
            design.data.unwrap(),
            json!({
                "created_at_unix": 1716990000,
                "updated_at_unix": 1716993600,
                "page_count": 3
            })
        );
    }
}
