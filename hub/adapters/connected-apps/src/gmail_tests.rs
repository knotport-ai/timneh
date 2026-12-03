use super::*;
use std::collections::VecDeque;
use std::time::Instant;

type FixtureResponse = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Result<Value, http::HttpError>,
);

#[derive(Default)]
struct Fake {
    requests: VecDeque<FixtureResponse>,
    waits: Vec<Duration>,
    finish_deadline_on_wait: bool,
    finish_deadline_on_error: bool,
}

impl Fake {
    fn response(
        &mut self,
        path: &'static str,
        query: &[(&'static str, &'static str)],
        data: Value,
    ) {
        self.requests.push_back((path, query.to_vec(), Ok(data)));
    }

    fn gone(&mut self, path: &'static str, query: &[(&'static str, &'static str)]) {
        self.error(path, query, http::HttpError::for_status(404));
    }

    fn error(
        &mut self,
        path: &'static str,
        query: &[(&'static str, &'static str)],
        error: http::HttpError,
    ) {
        self.requests.push_back((path, query.to_vec(), Err(error)));
    }

    fn message(&mut self, path: &'static str, text: &str) {
        self.response(
            path,
            &[("format", "minimal")],
            json!({"labelIds": ["INBOX"]}),
        );
        self.full_message(path, text);
    }

    fn full_message(&mut self, path: &'static str, text: &str) {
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
        let (expected, fields, response) = self.requests.pop_front().expect("unexpected request");
        assert_eq!(path, expected);
        for field in fields {
            assert!(query.contains(&field));
        }
        if self.finish_deadline_on_error && response.is_err() {
            http::finish_deadline();
        }
        response
    }

    fn wait(&mut self, delay: Duration) {
        self.waits.push(delay);
        if self.finish_deadline_on_wait {
            http::finish_deadline();
        }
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
    assert!(api.requests.is_empty());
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
    assert!(api.requests.is_empty());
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
    assert!(api.requests.is_empty());
    let mut cursor = resume(&cursor, &config, 10);
    let mut next = Output::limited(1);
    api.message("messages/m1", "first");
    assert!(cursor.step(&mut next, &mut api, &config, 10).unwrap());
    assert_eq!(next.records.len(), 1);
    assert!(api.requests.is_empty());
}

#[test]
fn retries_gmail_message_rate_limits_and_writes_the_message() {
    for (status, reason, retry_after, wait) in [
        (403, Some("rateLimitExceeded"), None, 1),
        (403, Some("userRateLimitExceeded"), Some(3), 3),
        (429, None, Some(9), 9),
    ] {
        let config = config();
        let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
        let mut api = Fake::default();
        api.response("messages", &[], json!({"messages": [{"id": "m1"}]}));
        api.response(
            "messages/m1",
            &[("format", "minimal")],
            json!({"labelIds": ["INBOX"]}),
        );
        let mut error = http::HttpError::for_status(status);
        error.reason = reason.map(str::to_owned);
        error.retry_after = retry_after.map(Duration::from_secs);
        api.error("messages/m1", &[("format", "full")], error);
        api.full_message("messages/m1", "Fixture message");

        let mut out = Output::limited(5);
        assert!(cursor.step(&mut out, &mut api, &config, 10).unwrap());
        assert_eq!(out.records.len(), 1);
        assert_eq!(out.records[0].text.as_deref(), Some("Fixture message"));
        assert_eq!(api.waits, [Duration::from_secs(wait)]);
        assert!(api.requests.is_empty());
    }
}

fn assert_interrupted_message_resumes(
    budget: Duration,
    queue_errors: impl FnOnce(&mut Fake),
) -> Vec<Duration> {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    api.response(
        "messages",
        &[],
        json!({"messages": [{"id": "m1"}, {"id": "m2"}]}),
    );
    api.message("messages/m1", "First");
    api.response(
        "messages/m2",
        &[("format", "minimal")],
        json!({"labelIds": ["INBOX"]}),
    );
    queue_errors(&mut api);

    let mut first = Output::limited(5);
    http::with_deadline(Instant::now() + budget, || {
        assert!(cursor.step(&mut first, &mut api, &config, 10).unwrap());
        assert_eq!(http::remaining_time(), Some(Duration::ZERO));
    });
    assert!(api.requests.is_empty());
    assert_eq!(first.records.len(), 1);
    assert_eq!(first.records[0].text.as_deref(), Some("First"));

    let mut cursor = resume(&cursor, &config, 10);
    let mut next = Output::limited(5);
    api.message("messages/m2", "Second");
    assert!(cursor.step(&mut next, &mut api, &config, 10).unwrap());
    assert_eq!(next.records.len(), 1);
    assert_eq!(next.records[0].text.as_deref(), Some("Second"));
    assert!(api.requests.is_empty());
    api.waits
}

#[test]
fn stops_at_the_backoff_deadline_and_resumes_the_unwritten_message() {
    for finish_deadline_on_wait in [false, true] {
        let budget = if finish_deadline_on_wait { 30 } else { 5 };
        let waits = assert_interrupted_message_resumes(Duration::from_secs(budget), |api| {
            api.finish_deadline_on_wait = finish_deadline_on_wait;
            let mut error = http::HttpError::for_status(429);
            error.retry_after = Some(Duration::from_secs(8));
            api.error("messages/m2", &[("format", "full")], error);
        });
        if finish_deadline_on_wait {
            assert_eq!(waits, [Duration::from_secs(8)]);
        } else {
            assert!(waits.is_empty());
        }
    }
}

#[test]
fn exhausted_rate_limit_retries_resume_the_unwritten_message() {
    for status in [403, 429] {
        let waits = assert_interrupted_message_resumes(Duration::from_secs(35), |api| {
            for _ in 0..=MAX_RETRIES {
                let mut error = http::HttpError::for_status(status);
                if status == 403 {
                    error.reason = Some("rateLimitExceeded".into());
                }
                api.error("messages/m2", &[("format", "full")], error);
            }
        });
        assert_eq!(waits, [1, 2, 4, 8].map(Duration::from_secs));
    }
}

#[test]
fn no_status_failure_at_deadline_resumes_the_unwritten_message() {
    let waits = assert_interrupted_message_resumes(Duration::from_secs(35), |api| {
        api.finish_deadline_on_error = true;
        api.error("messages/m2", &[("format", "full")], http::HttpError::OTHER);
    });
    assert!(waits.is_empty());
}

#[test]
fn no_status_failure_with_time_left_still_fails_the_poll() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    api.error("messages", &[], http::HttpError::OTHER);
    let mut out = Output::limited(5);
    let error = http::with_deadline(Instant::now() + Duration::from_secs(35), || {
        cursor.step(&mut out, &mut api, &config, 10).unwrap_err()
    });
    assert_eq!(error.code, "source_unavailable");
    assert!(api.waits.is_empty());
    assert!(api.requests.is_empty());
}

#[test]
fn oversized_response_at_deadline_stays_a_size_error() {
    let mut api = Fake::default();
    api.error(
        "profile",
        PROFILE_FIELDS,
        http::HttpError::response_too_large(),
    );
    http::with_deadline(Instant::now(), || {
        assert!(matches!(
            retry_get(&mut api, "profile", PROFILE_FIELDS),
            Err(RequestError::Failed(error)) if error.too_large()
        ));
    });
}

#[test]
fn forbidden_gmail_message_still_fails_without_a_retry() {
    let config = config();
    let mut cursor = Cursor::open(None, &fixture_profile(10), &config).unwrap();
    let mut api = Fake::default();
    api.response("messages", &[], json!({"messages": [{"id": "m1"}]}));
    let mut error = http::HttpError::for_status(403);
    error.reason = Some("forbidden".into());
    api.error("messages/m1", &[("format", "minimal")], error);

    let mut out = Output::limited(5);
    let error = cursor.step(&mut out, &mut api, &config, 10).unwrap_err();
    assert_eq!(error.code, "source_unavailable");
    assert_eq!(
        error.message,
        "Gmail request failed: connected app returned HTTP 403 (forbidden)"
    );
    assert!(out.records.is_empty());
    assert!(api.waits.is_empty());
    assert!(api.requests.is_empty());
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
    api.requests.push_back((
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
    assert!(api.requests.is_empty());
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
    api.requests.push_back((
        "messages/m1",
        vec![("format", "full")],
        Err(http::HttpError::for_status(503)),
    ));
    assert!(emit_message(&mut out, &mut api, &config, "fixture", "m1").is_err());
    assert!(api.requests.is_empty());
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
    api.requests.push_back((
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
    assert!(api.requests.is_empty());
}
