use super::*;

/// A credential path that is absolute on every platform. Tests that only
/// parse a selection never read it.
fn credential_path() -> String {
    std::env::temp_dir()
        .join("linger-test-credentials")
        .join("credentials.json")
        .to_string_lossy()
        .into_owned()
}

fn selection(names: &[&str]) -> Selection {
    let resources: Vec<_> = names
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "kind": "google-drive",
                "id": format!("{name}-id"),
                "credential_file": credential_path(),
            })
        })
        .collect();
    Selection::parse(json!({"resources": resources})).unwrap()
}

fn snapshot_poll(
    entry: &Entry,
    state: &mut SourceState,
    fetch: impl FnOnce(&Entry) -> Result<Snapshot, Error>,
    emit: impl FnOnce(Record) -> Result<(), Error>,
) -> Result<bool, Error> {
    let SourceState::Snapshot(version) = state else {
        panic!("expected snapshot state");
    };
    entry.poll_snapshot(version, fetch, emit)
}

fn snapshot(text: &str) -> Snapshot {
    Snapshot::new(Kind::Document, text)
}

#[test]
fn revisions_are_retry_stable_and_link_back_to_the_previous_record() {
    let selection = selection(&["design"]);
    let entry = &selection.resources[0];
    let (original, first) = entry.change(None, snapshot("Original")).unwrap().unwrap();
    assert!(
        entry
            .change(Some(&original), snapshot("Original"))
            .unwrap()
            .is_none()
    );
    let (second, edited) = entry
        .change(Some(&original), snapshot("Edited"))
        .unwrap()
        .unwrap();
    let (_, replayed) = entry
        .change(Some(&original), snapshot("Edited"))
        .unwrap()
        .unwrap();
    let (_, reverted) = entry
        .change(Some(&second), snapshot("Original"))
        .unwrap()
        .unwrap();
    assert_eq!(replayed, edited);
    assert_eq!(edited.replaces.as_deref(), Some(first.key.as_str()));
    assert_eq!(reverted.replaces.as_deref(), Some(edited.key.as_str()));
    assert_ne!(reverted.key, first.key);
    assert_eq!(reverted.data.unwrap()["source"]["name"], "design");

    let mut different_account = snapshot("Original");
    different_account.account = Some("another-account".into());
    assert_eq!(
        entry
            .change(Some(&original), different_account)
            .unwrap_err()
            .code,
        "invalid_cursor"
    );
}

#[test]
fn selection_edits_restart_the_sweep_and_keep_unrelated_versions() {
    let original = selection(&["archive", "keep", "remove"]);
    let mut cursor = Cursor::load(None, &original).unwrap();
    for _ in 0..2 {
        cursor
            .step(&original, |entry, state| {
                snapshot_poll(entry, state, |entry| Ok(snapshot(&entry.name)), |_| Ok(()))
            })
            .unwrap();
    }
    let raw = serde_json::to_string(&cursor).unwrap();
    let reordered = selection(&["remove", "archive", "keep"]);
    assert_eq!(Cursor::load(Some(&raw), &reordered).unwrap().next, 2);

    let updated = selection(&["keep", "added"]);
    let mut cursor = Cursor::load(Some(&raw), &updated).unwrap();
    assert_eq!(cursor.next, 0);
    assert_eq!(cursor.states.len(), 1);
    let mut emitted = Vec::new();
    for _ in 0..2 {
        cursor
            .step(&updated, |entry, state| {
                snapshot_poll(
                    entry,
                    state,
                    |entry| Ok(snapshot(&entry.name)),
                    |record| {
                        emitted.push(record);
                        Ok(())
                    },
                )
            })
            .unwrap();
    }
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].text.as_deref(), Some("added"));
    assert!(!raw.contains("linger-test-credentials"));
}

#[test]
fn fetch_failure_advances_to_healthy_resources_and_failed_emit_does_not_advance() {
    let selection = selection(&["a", "b", "c"]);
    let mut cursor = Cursor::load(None, &selection).unwrap();
    let failure = cursor
        .step(&selection, |_entry, _state| {
            Err(Error::source("Provider unavailable"))
        })
        .unwrap();
    assert!(matches!(failure, Step::Failed(_)));
    assert_eq!(cursor.next, 1);
    assert!(matches!(
        cursor.states.values().next(),
        Some(SourceState::Snapshot(None))
    ));

    let mut emitted = Vec::new();
    cursor
        .step(&selection, |entry, state| {
            snapshot_poll(
                entry,
                state,
                |entry| Ok(snapshot(&entry.name)),
                |record| {
                    emitted.push(record);
                    Ok(())
                },
            )
        })
        .unwrap();
    assert_eq!(emitted[0].text.as_deref(), Some("b"));
    assert_eq!(cursor.next, 2);
    assert!(
        cursor
            .step(&selection, |entry, state| snapshot_poll(
                entry,
                state,
                |entry| Ok(snapshot(&entry.name)),
                |_| Err(Error::new("output_closed", "Output unavailable"))
            ))
            .is_err()
    );
    assert_eq!(cursor.next, 2);
    assert_eq!(
        cursor
            .states
            .values()
            .filter(|state| matches!(state, SourceState::Snapshot(Some(_))))
            .count(),
        1
    );
}

#[test]
fn rejects_duplicate_local_names() {
    let one = json!({
        "name": "design",
        "kind": "google-drive",
        "id": "resource-id",
        "credential_file": credential_path(),
    });
    assert!(Selection::parse(json!({"resources": [one, one]})).is_err());
}

struct Output {
    remaining: usize,
    records: Vec<Record>,
}

impl Batch for Output {
    fn available(&self) -> bool {
        self.remaining > 0
    }

    fn write(
        &mut self,
        thread: Option<timneh_adapter_kit::Thread>,
        record: Record,
    ) -> Result<(), Error> {
        assert!(self.available());
        assert_eq!(
            thread.as_ref().map(|thread| &thread.key),
            record.thread.as_ref()
        );
        self.remaining -= 1;
        self.records.push(record);
        Ok(())
    }
}

struct TemporaryCredential(std::path::PathBuf);

impl Drop for TemporaryCredential {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temporary_credential() -> TemporaryCredential {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::time::SystemTime;

    let serial = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let file = TemporaryCredential(std::env::temp_dir().join(format!("linger-fixture-{serial}")));
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file.0)
        .unwrap();
    writeln!(
        writer,
        "{}",
        json!({
            "client_id": "fixture",
            "client_secret": "fixture",
            "refresh_token": "fixture",
            "token": "fixture",
        })
    )
    .unwrap();
    drop(writer);
    file
}

#[test]
fn mixed_sources_keep_independent_progress_through_limits_and_failures() {
    let file = temporary_credential();
    let entries: Vec<_> = [
        ("a-mail", "gmail-label", "INBOX"),
        ("b-chat", "slack-channel", "C123"),
        ("c-issue", "github-issue", "example/demo/1"),
    ]
    .into_iter()
    .map(
        |(name, kind, id)| json!({"name": name, "kind": kind, "id": id, "credential_file": file.0}),
    )
    .collect();
    let selection = Selection::parse(json!({"resources": entries})).unwrap();
    for entry in &selection.resources {
        entry.check_local().unwrap();
    }

    let mut slack_attempts = 0;
    let mut gmail_lists = 0;
    http::with_fixture(
        Box::new(move |url, query| {
            let value = match url {
                "https://oauth2.googleapis.com/token" => json!({"access_token": "fixture"}),
                "https://gmail.googleapis.com/gmail/v1/users/me/profile" => {
                    json!({"emailAddress": "fixture@example.test", "historyId": "10"})
                }
                "https://gmail.googleapis.com/gmail/v1/users/me/messages" => {
                    gmail_lists += 1;
                    assert_eq!(gmail_lists, 1);
                    assert!(query.contains(&("labelIds", "INBOX")));
                    json!({"messages": [{"id": "m1"}, {"id": "m2"}]})
                }
                "https://gmail.googleapis.com/gmail/v1/users/me/messages/m1"
                | "https://gmail.googleapis.com/gmail/v1/users/me/messages/m2" => json!({
                    "labelIds": ["INBOX"],
                    "threadId": "mail-thread",
                    "internalDate": "1700000000123",
                    "snippet": url.rsplit('/').next().unwrap(),
                }),
                "https://gmail.googleapis.com/gmail/v1/users/me/history" => {
                    assert!(query.contains(&("startHistoryId", "10")));
                    json!({"historyId": "10"})
                }
                "https://slack.com/api/auth.test" => json!({"ok": true, "team_id": "T123"}),
                "https://slack.com/api/conversations.history" => {
                    assert!(query.contains(&("channel", "C123")));
                    slack_attempts += 1;
                    match slack_attempts {
                        1 => return Err(http::HttpError::for_status(503)),
                        2 => json!({"ok": true, "messages": [{
                            "ts": "5.000001", "type": "message", "user": "U123", "text": "chat",
                        }]}),
                        _ => {
                            assert!(query.contains(&("oldest", "5.000001")));
                            json!({"ok": true, "messages": []})
                        }
                    }
                }
                "https://api.github.com/repos/example/demo/issues/1" => {
                    json!({"number": 1, "id": 123, "title": "issue"})
                }
                _ => panic!("unexpected fixture request"),
            };
            Ok(value)
        }),
        || {
            let mut output = Output {
                remaining: 1,
                records: Vec::new(),
            };
            let mut cursor = Cursor::load(None, &selection).unwrap();
            let step = cursor
                .step(&selection, |entry, state| entry.poll(state, &mut output))
                .unwrap();
            assert!(matches!(step, Step::Visited));
            assert!(!output.available());
            assert!(cursor.more);

            let encoded = serde_json::to_string(&cursor).unwrap();
            assert!(!encoded.contains(file.0.to_str().unwrap()));
            let mut cursor = Cursor::load(Some(&encoded), &selection).unwrap();
            assert_eq!(cursor.next, 1);
            output.remaining = usize::MAX;
            let step = cursor
                .step(&selection, |entry, state| entry.poll(state, &mut output))
                .unwrap();
            assert!(matches!(step, Step::Failed(_)));
            cursor
                .step(&selection, |entry, state| entry.poll(state, &mut output))
                .unwrap();
            assert_eq!(cursor.finish_round(), (true, 1));

            for expected_more in [true, false] {
                let encoded = serde_json::to_string(&cursor).unwrap();
                cursor = Cursor::load(Some(&encoded), &selection).unwrap();
                for _ in &selection.resources {
                    let step = cursor
                        .step(&selection, |entry, state| entry.poll(state, &mut output))
                        .unwrap();
                    assert!(matches!(step, Step::Visited));
                }
                assert_eq!(cursor.finish_round(), (expected_more, 0));
            }
            let text: Vec<_> = output
                .records
                .iter()
                .filter_map(|record| record.text.as_deref())
                .collect();
            assert_eq!(text, ["m1", "issue", "m2", "chat"]);
        },
    );
}

#[test]
fn gmail_rate_limit_checkpoints_the_round_and_retries_the_pending_message() {
    let file = temporary_credential();
    let selection = Selection::parse(json!({"resources": [{
        "name": "a-mail", "kind": "gmail-label", "id": "INBOX", "credential_file": file.0
    }, {
        "name": "b-issue", "kind": "github-issue", "id": "example/demo/1", "credential_file": file.0
    }]}))
    .unwrap();
    let mut first_attempt = true;
    let mut list_requests = 0;
    http::with_fixture(
        Box::new(move |url, query| {
            let value = match url {
                "https://oauth2.googleapis.com/token" => json!({"access_token": "fixture"}),
                "https://gmail.googleapis.com/gmail/v1/users/me/profile" => {
                    json!({"emailAddress": "fixture@example.test", "historyId": "10"})
                }
                "https://gmail.googleapis.com/gmail/v1/users/me/messages" => {
                    list_requests += 1;
                    assert_eq!(list_requests, 1);
                    json!({"messages": [{"id": "m1"}, {"id": "m2"}]})
                }
                "https://gmail.googleapis.com/gmail/v1/users/me/messages/m1"
                | "https://gmail.googleapis.com/gmail/v1/users/me/messages/m2" => {
                    let id = url.rsplit('/').next().unwrap();
                    if id == "m2" && query.contains(&("format", "full")) && first_attempt {
                        first_attempt = false;
                        let mut error = http::HttpError::for_status(429);
                        error.retry_after = Some(Duration::from_secs(60));
                        return Err(error);
                    }
                    json!({
                        "labelIds": ["INBOX"], "threadId": "mail-thread",
                        "internalDate": "1700000000123", "snippet": id,
                    })
                }
                "https://api.github.com/repos/example/demo/issues/1" => {
                    json!({"number": 1, "id": 123, "title": "Issue fixture"})
                }
                _ => panic!("unexpected fixture request"),
            };
            Ok(value)
        }),
        || {
            let mut cursor = Cursor::load(None, &selection).unwrap();
            let mut first = Output {
                remaining: 5,
                records: Vec::new(),
            };
            let (step, stopped) = cursor
                .step_before_deadline(&selection, Instant::now() + POLL_TIME, |entry, state| {
                    entry.poll(state, &mut first)
                })
                .unwrap();
            assert!(matches!(step, Step::Visited));
            assert!(stopped);
            assert_eq!(first.records.len(), 1);
            assert_eq!(first.records[0].text.as_deref(), Some("m1"));
            assert_eq!(cursor.next, 1);

            let checkpoint = serde_json::to_string(&cursor).unwrap();
            let mut cursor = Cursor::load(Some(&checkpoint), &selection).unwrap();
            let mut second = Output {
                remaining: 5,
                records: Vec::new(),
            };
            let (step, stopped) = cursor
                .step_before_deadline(&selection, Instant::now() + POLL_TIME, |entry, state| {
                    entry.poll(state, &mut second)
                })
                .unwrap();
            assert!(matches!(step, Step::Visited));
            assert!(!stopped);
            assert_eq!(second.records.len(), 1);
            assert!(
                second.records[0]
                    .text
                    .as_deref()
                    .unwrap()
                    .contains("Issue fixture")
            );
            assert_eq!(cursor.finish_round(), (true, 0));

            let checkpoint = serde_json::to_string(&cursor).unwrap();
            let mut cursor = Cursor::load(Some(&checkpoint), &selection).unwrap();
            let mut third = Output {
                remaining: 5,
                records: Vec::new(),
            };
            let (step, stopped) = cursor
                .step_before_deadline(&selection, Instant::now() + POLL_TIME, |entry, state| {
                    entry.poll(state, &mut third)
                })
                .unwrap();
            assert!(matches!(step, Step::Visited));
            assert!(!stopped);
            assert_eq!(third.records.len(), 1);
            assert_eq!(third.records[0].text.as_deref(), Some("m2"));
        },
    );
}

#[test]
fn maximal_gmail_backfills_fit_in_the_shared_cursor() {
    let mut selection = Selection::parse(json!({
        "resources": (0..MAX_RESOURCES).map(|index| {
            let (kind, id) = if index < MAX_GMAIL_LABELS {
                ("gmail-label", "INBOX")
            } else {
                ("github-issue", "example/demo/1")
            };
            json!({
                "name": format!("selected-{index}"),
                "kind": kind,
                "id": id,
                "credential_file": credential_path()
            })
        }).collect::<Vec<_>>()
    }))
    .unwrap();
    let mut cursor = Cursor::load(None, &selection).unwrap();
    let pending = vec!["a".repeat(128); 25];
    for entry in &selection.resources {
        let state = if entry.kind == "gmail-label" {
            json!({"gmail": {
                "version": 1,
                "mailbox": "a".repeat(16),
                "label": "b".repeat(128),
                "sync": {
                    "phase": "backfill",
                    "anchor": u64::MAX,
                    "page": "\"".repeat(4096),
                    "pending": pending,
                }
            }})
        } else {
            json!({"snapshot": {
                "identity": "c".repeat(16),
                "content": "d".repeat(16),
                "revision": "e".repeat(16)
            }})
        };
        cursor
            .states
            .insert(entry.binding(), serde_json::from_value(state).unwrap());
    }
    let raw = serde_json::to_string(&cursor).unwrap();
    assert!(raw.chars().count() < validate::MAX_CURSOR_CHARS);
    Cursor::load(Some(&raw), &selection).unwrap();

    let last = selection
        .resources
        .iter_mut()
        .find(|entry| entry.kind != "gmail-label")
        .unwrap();
    last.kind = "gmail-label".into();
    last.id = "INBOX".into();
    let excessive = selection
        .resources
        .into_iter()
        .map(|entry| {
            json!({
                "name": entry.name,
                "kind": entry.kind,
                "id": entry.id,
                "credential_file": entry.credential_file,
            })
        })
        .collect::<Vec<_>>();
    assert!(Selection::parse(json!({"resources": excessive})).is_err());
}

fn mixed_selection() -> Selection {
    let entry = |name: &str, kind: &str, id: &str| {
        json!({
            "name": name,
            "kind": kind,
            "id": id,
            "credential_file": credential_path(),
        })
    };
    Selection::parse(json!({"resources": [
        entry("inbox", "gmail-label", "INBOX"),
        entry("roadmap", "notion-page", "page-id"),
        entry("design", "google-drive", "file-id"),
    ]}))
    .unwrap()
}

fn enabled(names: &[&'static str]) -> BTreeSet<&'static str> {
    names.iter().copied().collect()
}

#[test]
fn every_resource_kind_has_a_listed_connector() {
    let kinds = productivity::KINDS
        .iter()
        .chain(work::KINDS)
        .chain(jobs::KINDS)
        .chain(&["gmail-label", "slack-channel"]);
    let mut used = BTreeSet::new();
    for kind in kinds {
        let name = connector(kind).unwrap_or_else(|| panic!("{kind} has no connector"));
        assert!(CONNECTORS.contains(&name), "{name} is not listed");
        used.insert(name);
    }
    assert_eq!(used.len(), CONNECTORS.len());
}

#[test]
fn approval_refuses_resources_of_connectors_that_are_not_enabled() {
    let error = mixed_selection()
        .limit(&enabled(&["gmail", "notion"]), Limit::Refuse)
        .err()
        .unwrap();
    assert_eq!(
        error,
        "Resource design uses google-drive, which is not enabled for this source"
    );
    let all = enabled(&["gmail", "notion", "google-drive"]);
    assert_eq!(
        mixed_selection()
            .limit(&all, Limit::Refuse)
            .unwrap()
            .resources
            .len(),
        3
    );
}

#[test]
fn collection_leaves_out_resources_of_connectors_that_are_not_enabled() {
    let kept = mixed_selection()
        .limit(&enabled(&["gmail", "notion"]), Limit::Skip)
        .unwrap();
    let names: Vec<_> = kept.resources.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["inbox", "roadmap"]);
    assert_eq!(
        mixed_selection()
            .limit(&enabled(&["canva"]), Limit::Skip)
            .err()
            .unwrap(),
        "No selected resource uses an enabled connector"
    );
}

#[test]
fn the_connectors_setting_names_each_known_connector_once() {
    let config = |connectors: Value| -> Config {
        serde_json::from_value(json!({
            "sources_file": "/path/to/private/resources.json",
            "connectors": connectors,
        }))
        .unwrap()
    };
    assert_eq!(
        config(json!(["notion", "gmail"])).enabled().unwrap(),
        Some(enabled(&["gmail", "notion"]))
    );
    assert_eq!(
        config(json!(["gmail", "mystery"])).enabled().unwrap_err(),
        "Unknown connector mystery"
    );
    assert_eq!(
        config(json!(["gmail", "gmail"])).enabled().unwrap_err(),
        "Connector gmail is listed twice"
    );
    assert_eq!(
        config(json!([])).enabled().unwrap_err(),
        "Enable at least one connector"
    );
    let unset: Config =
        serde_json::from_value(json!({"sources_file": "/path/to/private/resources.json"})).unwrap();
    assert_eq!(unset.enabled().unwrap(), None);
}

#[test]
fn the_manifest_offers_every_connector_as_a_setting() {
    let manifest = Linger.manifest();
    let items = &manifest.config["properties"]["connectors"]["items"]["enum"];
    assert_eq!(items, &json!(CONNECTORS));
}
