use super::*;
use std::collections::VecDeque;

type FixtureResponse = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Result<Value, http::HttpError>,
);

#[derive(Default)]
struct Fake(VecDeque<FixtureResponse>);

impl Fake {
    fn response(
        &mut self,
        path: &'static str,
        query: &[(&'static str, &'static str)],
        data: Value,
    ) {
        self.0.push_back((path, query.to_vec(), Ok(data)));
    }

    fn gone(&mut self, path: &'static str, query: &[(&'static str, &'static str)]) {
        self.0
            .push_back((path, query.to_vec(), Err(http::HttpError::for_status(404))));
    }

    fn message(&mut self, path: &'static str, text: &str) {
        self.response(
            path,
            &[("format", "minimal")],
            json!({"labelIds": ["INBOX"]}),
        );
        self.response(
            path,
            &[("format", "full")],
            json!({
                "labelIds": ["INBOX"],
                "threadId": "thread",
                "internalDate": "1700000000123",
                "snippet": text,
            }),
        );
    }
}

impl Mailbox for Fake {
    fn get(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Value, http::HttpError> {
        let (expected, fields, response) = self.0.pop_front().expect("unexpected request");
        assert_eq!(path, expected);
        for field in fields {
            assert!(query.contains(&field));
        }
        response
    }
}

struct Output {
    records: Vec<Record>,
    limit: usize,
    availability_checks: std::cell::Cell<usize>,
}

impl Output {
    fn limited(limit: usize) -> Self {
        Self {
            records: Vec::new(),
            limit,
            availability_checks: std::cell::Cell::new(usize::MAX),
        }
    }

    fn append(&mut self, other: Self) {
        self.records.extend(other.records);
    }
}

impl Batch for Output {
    fn available(&self) -> bool {
        let checks = self.availability_checks.get();
        self.availability_checks.set(checks.saturating_sub(1));
        self.records.len() < self.limit && checks > 0
    }

    fn write(&mut self, thread: Option<Thread>, record: Record) -> Result<(), Error> {
        let thread = thread.unwrap();
        assert_eq!(record.thread.as_deref(), Some(thread.key.as_str()));
        assert_eq!(record.seq, Some(1700000000123));
        assert_eq!(
            record.occurred_at.as_deref(),
            Some("2023-11-14T22:13:20.123Z")
        );
        self.records.push(record);
        Ok(())
    }
}

fn config() -> Config {
    Config::new("INBOX", "/fixtures/oauth.json")
}

fn fixture_profile(head: u64) -> Profile {
    Profile {
        mailbox: "0123456789abcdef".into(),
        head,
    }
}

fn resume(cursor: &Cursor, config: &Config, head: u64) -> Cursor {
    Cursor::open(
        Some(&serde_json::to_string(cursor).unwrap()),
        &fixture_profile(head),
        config,
    )
    .unwrap()
}

#[test]
fn backfill_replays_pending_ids_and_catches_arrivals_then_idles() {
    let mut api = Fake::default();
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();

    api.response(
        "messages",
        &[("labelIds", "INBOX")],
        json!({
            "messages": [{"id": "m2"}, {"id": "m1"}],
            "nextPageToken": "older",
        }),
    );
    api.message("messages/m2", "second");
    let mut first = Output::limited(1);
    assert!(cursor.step(&mut first, &mut api, &config, 10).unwrap());
    let mut cursor = resume(&cursor, &config, 12);
    let mut second = Output::limited(10);
    api.message("messages/m1", "first");
    assert!(cursor.step(&mut second, &mut api, &config, 12).unwrap());
    api.response("messages", &[("pageToken", "older")], json!({}));
    assert!(cursor.step(&mut second, &mut api, &config, 12).unwrap());

    api.response(
        "history",
        &[("startHistoryId", "10")],
        json!({
            "history": [{
                "id": "12",
                "messagesAdded": [{"message": {"id": "m3"}}],
                "messagesDeleted": [{"message": {"id": "m1"}}]
            }],
            "historyId": "12"
        }),
    );
    api.message("messages/m3", "arrived during backfill");
    assert!(!cursor.step(&mut second, &mut api, &config, 12).unwrap());

    let mut cursor = resume(&cursor, &config, 12);
    api.response(
        "history",
        &[("startHistoryId", "12")],
        json!({"historyId": "12"}),
    );
    assert!(!cursor.step(&mut second, &mut api, &config, 12).unwrap());
    first.append(second);
    let keys = first
        .records
        .iter()
        .map(|record| record.key.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "gmail:0123456789abcdef:message:m2",
            "gmail:0123456789abcdef:message:m1",
            "gmail:0123456789abcdef:message:m3"
        ]
    );
    assert!(api.0.is_empty());
}

#[test]
fn history_resumes_within_a_change_and_skips_gone_or_unselected_messages() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    cursor.sync = Sync::history(10);
    let mut api = Fake::default();
    let page = json!({
        "history": [{
            "id": "19",
            "messagesAdded": [{"message": {"id": "deleted"}}, {"message": {"id": "unselected"}}],
            "labelsAdded": [
                {"message": {"id": "m2"}, "labelIds": ["INBOX"]},
                {"message": {"id": "m1"}, "labelIds": ["INBOX"]}
            ]
        }],
        "nextPageToken": "later",
        "historyId": "31"
    });
    api.response("history", &[("startHistoryId", "10")], page.clone());
    api.gone("messages/deleted", &[("format", "minimal")]);
    api.message("messages/m1", "first");
    let mut first = Output::limited(1);
    assert!(cursor.step(&mut first, &mut api, &config, 31).unwrap());

    let mut second = Output::limited(2);
    let mut cursor = resume(&cursor, &config, 31);
    api.response("history", &[("startHistoryId", "10")], page);
    api.message("messages/m2", "second");
    api.response(
        "messages/unselected",
        &[("format", "minimal")],
        json!({"labelIds": ["SENT"]}),
    );
    assert!(cursor.step(&mut second, &mut api, &config, 31).unwrap());
    api.response(
        "history",
        &[("startHistoryId", "19")],
        json!({"historyId": "31"}),
    );
    assert!(!cursor.step(&mut second, &mut api, &config, 31).unwrap());
    assert_eq!(first.records[0].text.as_deref(), Some("first"));
    assert_eq!(second.records.len(), 1);
    assert_eq!(second.records[0].text.as_deref(), Some("second"));
    assert!(api.0.is_empty());
}

#[test]
fn expired_history_recovers_with_new_backfill_and_cursor_rejects_scope_changes() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    cursor.sync = Sync::history(10);
    let mut api = Fake::default();
    let mut out = Output::limited(5);
    api.gone("history", &[("startHistoryId", "10")]);
    assert!(cursor.step(&mut out, &mut api, &config, 20).unwrap());
    assert!(matches!(cursor.sync, Sync::Backfill { anchor: 20, .. }));

    let encoded = serde_json::to_string(&cursor).unwrap();
    let changed = Config {
        label_id: "SENT".into(),
        ..config
    };
    assert!(Cursor::open(Some(&encoded), &fixture_profile(20), &changed).is_err());
    let different_mailbox = Profile {
        mailbox: "other".into(),
        head: 20,
    };
    assert!(Cursor::open(Some(&encoded), &different_mailbox, &changed).is_err());
}

#[test]
fn interrupted_metadata_read_keeps_candidate_pending() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    let mut first = Output::limited(1);
    first.availability_checks.set(2);
    api.response("messages", &[], json!({"messages": [{"id": "m1"}]}));
    api.response(
        "messages/m1",
        &[("format", "minimal")],
        json!({"labelIds": ["INBOX"]}),
    );
    assert!(cursor.step(&mut first, &mut api, &config, 10).unwrap());
    assert!(first.records.is_empty());
    assert!(api.0.is_empty());
    let mut cursor = resume(&cursor, &config, 10);
    let mut next = Output::limited(1);
    api.message("messages/m1", "first");
    assert!(cursor.step(&mut next, &mut api, &config, 10).unwrap());
    assert_eq!(next.records.len(), 1);
    assert!(api.0.is_empty());
}

#[test]
fn reads_plain_alternative_and_ignores_attached_text() {
    let message = json!({
        "threadId": "thread",
        "internalDate": "1700000000123",
        "snippet": "summary",
        "payload": {
            "mimeType": "multipart/mixed",
            "headers": [{"name": "subject", "value": "Fixture subject"}],
            "parts": [
                {"mimeType": "text/plain", "filename": "attachment.txt", "body": {"data": "YXR0YWNobWVudA"}},
                {"mimeType": "multipart/alternative", "parts": [
                    {"mimeType": "text/html", "body": {"data": "PGI-aHRtbDwvYj4"}},
                    {"mimeType": "text/plain", "body": {"data": "cGxhaW4"}}
                ]}
            ]
        }
    });
    let (_, record) = message_record(&message, "fixture", "m1").unwrap();
    assert_eq!(record.text.as_deref(), Some("plain"));
    assert_eq!(record.data.unwrap()["subject"], "Fixture subject");
    let mut absent = message;
    absent.as_object_mut().unwrap().remove("payload");
    let (_, record) = message_record(&absent, "fixture", "m2").unwrap();
    assert_eq!(record.text.as_deref(), Some("summary"));
}

#[test]
fn oversized_messages_keep_summary_and_allow_cursor_progress() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    let mut out = Output::limited(5);
    api.response(
        "messages",
        &[],
        json!({"messages": [{"id": "m1"}, {"id": "m2"}]}),
    );
    api.response(
        "messages/m1",
        &[("format", "minimal")],
        json!({"labelIds": ["INBOX"], "sizeEstimate": 13000000}),
    );
    let summary = json!({
        "labelIds": ["INBOX"],
        "threadId": "thread",
        "internalDate": "1700000000123",
        "snippet": "Fixture preview",
        "payload": {"headers": [{"name": "Subject", "value": "Fixture subject"}]}
    });
    let fields = (
        "fields",
        "threadId,labelIds,internalDate,snippet,payload(headers)",
    );
    api.response("messages/m1", &[fields], summary.clone());
    api.response(
        "messages/m2",
        &[("format", "minimal")],
        json!({"labelIds": ["INBOX"]}),
    );
    api.0.push_back((
        "messages/m2",
        vec![("format", "full")],
        Err(http::HttpError::response_too_large()),
    ));
    api.response("messages/m2", &[fields], summary);
    assert!(cursor.step(&mut out, &mut api, &config, 10).unwrap());
    assert!(matches!(
        cursor.sync,
        Sync::History {
            after: 10,
            offset: 0
        }
    ));
    assert_eq!(out.records.len(), 2);
    for record in out.records {
        assert_eq!(record.text.as_deref(), Some("Fixture preview"));
        assert_eq!(record.data.unwrap()["body_omitted"], "message_too_large");
    }
    assert!(api.0.is_empty());
}

#[test]
fn transient_failure_does_not_use_the_body_free_fallback() {
    let config = config();
    let mut api = Fake::default();
    let mut out = Output::limited(5);
    api.response(
        "messages/m1",
        &[("format", "minimal")],
        json!({"labelIds": ["INBOX"]}),
    );
    api.0.push_back((
        "messages/m1",
        vec![("format", "full")],
        Err(http::HttpError::for_status(503)),
    ));
    assert!(emit_message(&mut out, &mut api, &config, "fixture", "m1").is_err());
    assert!(api.0.is_empty());
    assert!(out.records.is_empty());
}

#[test]
fn failed_backfill_message_preserves_earlier_emits_in_the_same_step() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    api.response(
        "messages",
        &[("labelIds", "INBOX")],
        json!({"messages": [{"id": "m1"}, {"id": "m2"}]}),
    );
    api.message("messages/m1", "First");
    api.0.push_back((
        "messages/m2",
        vec![("format", "minimal")],
        Err(http::HttpError::for_status(503)),
    ));
    let mut out = Output::limited(usize::MAX);
    assert!(cursor.step(&mut out, &mut api, &config, 10).is_err());
    assert_eq!(out.records.len(), 1);

    let mut cursor = resume(&cursor, &config, 10);
    api.message("messages/m2", "Second");
    assert!(cursor.step(&mut out, &mut api, &config, 10).unwrap());
    let text: Vec<_> = out
        .records
        .iter()
        .filter_map(|record| record.text.as_deref())
        .collect();
    assert_eq!(text, ["First", "Second"]);
    assert!(api.0.is_empty());
}
