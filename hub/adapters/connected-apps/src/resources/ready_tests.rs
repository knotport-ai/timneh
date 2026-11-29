use super::*;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;
use timneh_adapter_kit::Error;

/// A private folder of its own for each test, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let serial = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "linger-ready-{name}-{}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn write(&self, name: &str, value: &Value) -> String {
        let path = self.file(name);
        fs::write(&path, value.to_string()).unwrap();
        private(&path, true);
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private(path: &str, private: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = (path, private);
}

fn run(input: &Value) -> Value {
    report(input)
}

const REFRESH: &str = "refresh-secret-value-0123";

fn sign_in() -> Value {
    json!({
        "type": "authorized_user",
        "client_id": "client.apps.example.test",
        "client_secret": "client-secret-value-0123",
        "refresh_token": REFRESH,
    })
}

fn selection(folder: &Folder, entries: &[(&str, &str, &str, &str)]) -> String {
    let resources: Vec<_> = entries
        .iter()
        .map(|(name, kind, id, credential)| {
            json!({"name": name, "kind": kind, "id": id, "credential_file": folder.file(credential)})
        })
        .collect();
    folder.write("resources.json", &json!({"resources": resources}))
}

fn app<'a>(report: &'a Value, connector: &str) -> &'a Value {
    report["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|app| app["connector"] == connector)
        .unwrap_or_else(|| panic!("no {connector} in {report}"))
}

#[test]
fn settings_without_a_selection_list_each_chosen_app_as_needing_resources() {
    let report = run(&json!({"config": {"connectors": ["gmail", "slack"]}}));
    assert_eq!(report["selection"], "not_set");
    assert_eq!(report["ready"], false);
    assert_eq!(app(&report, "gmail")["state"], "no_resources");
    assert_eq!(app(&report, "slack")["state"], "no_resources");
    assert_eq!(report["apps"].as_array().unwrap().len(), 2);

    let report = run(&json!({"config": {"connectors": ["mail-app"]}}));
    assert_eq!(report["selection"], "invalid");
    assert_eq!(report["ready"], false);
}

#[test]
fn a_missing_or_malformed_selection_file_is_named() {
    let folder = Folder::new("selection");
    let missing = folder.file("resources.json");
    let report = run(&json!({"config": {"sources_file": missing}}));
    assert_eq!(report["selection"], "missing");
    assert_eq!(report["ready"], false);

    let path = folder.write("resources.json", &json!({"resources": []}));
    let report = run(&json!({"config": {"sources_file": path}}));
    assert_eq!(report["selection"], "invalid");
    assert_eq!(report["detail"], "Select between 1 and 128 resources");

    fs::write(&path, "not json").unwrap();
    let report = run(&json!({"config": {"sources_file": path}}));
    assert_eq!(report["selection"], "invalid");
}

#[test]
fn each_credential_problem_gives_its_own_app_state() {
    let folder = Folder::new("credentials");
    let path = selection(
        &folder,
        &[
            ("work-mail", "gmail-label", "Label_4815", "gmail.json"),
            ("team-chat", "slack-channel", "C0123456789", "slack.json"),
            (
                "roadmap",
                "notion-page",
                "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
                "notion.json",
            ),
        ],
    );
    let config = json!({"config": {"sources_file": path}});

    let report = run(&config);
    assert_eq!(report["selection"], "ok");
    assert_eq!(report["resources"], 3);
    assert_eq!(app(&report, "gmail")["state"], "missing_credentials");
    assert_eq!(
        app(&report, "gmail")["resources"][0]["credential"],
        "missing"
    );
    assert_eq!(report["ready"], false);

    // A folder where a file belongs cannot be read as a credential.
    fs::create_dir(folder.file("gmail.json")).unwrap();
    folder.write("slack.json", &json!({"token": ""}));
    folder.write("notion.json", &json!({"token": "notion-token-value"}));
    let report = run(&config);
    assert_eq!(app(&report, "gmail")["state"], "unreadable_credentials");
    assert_eq!(app(&report, "slack")["state"], "invalid_credentials");
    assert!(
        app(&report, "slack")["resources"][0]["detail"]
            .as_str()
            .is_some_and(|detail| !detail.contains("slack-token")),
        "{report}"
    );
    assert_eq!(app(&report, "notion")["state"], "ready");
    assert_eq!(report["ready"], false);

    fs::remove_dir(folder.file("gmail.json")).unwrap();
    folder.write(
        "gmail.json",
        &json!({"type": "authorized_user", "client_id": "x"}),
    );
    folder.write("slack.json", &json!({"token": "slack-token-value"}));
    let report = run(&config);
    assert_eq!(app(&report, "gmail")["state"], "invalid_credentials");
    assert_eq!(app(&report, "slack")["state"], "ready");

    folder.write("gmail.json", &sign_in());
    let report = run(&config);
    assert_eq!(app(&report, "gmail")["state"], "ready");
    assert_eq!(report["ready"], true);

    // Names and kinds only: no resource ID, path or credential value.
    let text = report.to_string();
    for private in [
        "Label_4815",
        "C0123456789",
        "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
        REFRESH,
        "slack-token-value",
        folder.0.to_str().unwrap(),
    ] {
        assert!(!text.contains(private), "{private} in {text}");
    }
    assert!(text.contains("work-mail") && text.contains("gmail-label"));
}

#[cfg(unix)]
#[test]
fn a_credential_others_can_read_is_marked_not_private() {
    let folder = Folder::new("private");
    let path = selection(
        &folder,
        &[("work-mail", "gmail-label", "INBOX", "gmail.json")],
    );
    let credential = folder.write("gmail.json", &sign_in());
    let config = json!({"config": {"sources_file": path}});
    assert_eq!(run(&config)["private"], true);
    assert_eq!(app(&run(&config), "gmail")["resources"][0]["private"], true);
    private(&credential, false);
    let report = run(&config);
    assert_eq!(app(&report, "gmail")["resources"][0]["private"], false);
    assert_eq!(app(&report, "gmail")["state"], "ready");
}

#[test]
fn resources_of_apps_left_out_of_the_settings_are_not_enabled() {
    let folder = Folder::new("enabled");
    let path = selection(
        &folder,
        &[
            ("work-mail", "gmail-label", "INBOX", "gmail.json"),
            ("team-chat", "slack-channel", "C0123456789", "slack.json"),
        ],
    );
    folder.write("gmail.json", &sign_in());
    let report = run(&json!({"config": {
        "sources_file": path, "connectors": ["gmail", "outlook-mail"],
    }}));
    assert_eq!(app(&report, "gmail")["state"], "ready");
    assert_eq!(app(&report, "slack")["state"], "not_enabled");
    assert_eq!(app(&report, "slack")["enabled"], false);
    assert_eq!(app(&report, "outlook-mail")["state"], "no_resources");
    assert_eq!(report["ready"], true);
    let order: Vec<_> = report["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| app["connector"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["gmail", "slack", "outlook-mail"]);
}

#[test]
fn verifying_refreshes_each_google_sign_in_once_and_reads_no_mail() {
    let folder = Folder::new("verify");
    let path = selection(
        &folder,
        &[
            ("inbox", "gmail-label", "INBOX", "gmail.json"),
            ("sent", "gmail-label", "SENT", "gmail.json"),
            ("old-mail", "gmail-label", "INBOX", "old.json"),
            ("offline", "gmail-label", "INBOX", "offline.json"),
        ],
    );
    folder.write("gmail.json", &sign_in());
    let mut old = sign_in();
    old["refresh_token"] = json!("expired-refresh");
    folder.write("old.json", &old);
    let mut offline = sign_in();
    offline["refresh_token"] = json!("offline-refresh");
    folder.write("offline.json", &offline);
    let mut refreshes = Vec::new();
    let report = http::with_fixture(
        Box::new(move |url, fields| {
            assert_eq!(url, "https://oauth2.googleapis.com/token");
            let token = fields
                .iter()
                .find(|(key, _)| *key == "refresh_token")
                .unwrap()
                .1
                .to_owned();
            refreshes.push(token.clone());
            assert!(refreshes.iter().filter(|t| **t == token).count() == 1);
            match token.as_str() {
                REFRESH => Ok(json!({"access_token": "fresh"})),
                "expired-refresh" => Err(http::HttpError::for_status(400)),
                _ => Err(http::HttpError::for_status(503)),
            }
        }),
        || run(&json!({"config": {"sources_file": path}, "verify": true})),
    );
    let gmail = app(&report, "gmail");
    assert_eq!(gmail["state"], "expired_credentials");
    let resource = |name: &str| {
        gmail["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(resource("inbox")["verified"], true);
    assert_eq!(resource("sent")["verified"], true);
    assert_eq!(resource("old-mail")["credential"], "expired");
    assert_eq!(resource("offline")["credential"], "ok");
    assert_eq!(resource("offline")["verified"], false);
    assert_eq!(report["ready"], false);
    assert!(!report.to_string().contains("fresh\""));
}

#[test]
fn the_kit_answers_ready_through_the_adapter() {
    use timneh_adapter_kit::Adapter;
    let report = super::super::Linger
        .ready(&json!({"config": {"connectors": ["gmail"]}}))
        .unwrap();
    assert_eq!(report["selection"], "not_set");
}

#[test]
fn an_expired_sign_in_names_the_resource_its_app_and_the_fix() {
    let folder = Folder::new("expired");
    folder.write("gmail.json", &sign_in());
    let selection = Selection::parse(json!({"resources": [{
        "name": "work-mail", "kind": "gmail-label", "id": "INBOX",
        "credential_file": folder.file("gmail.json"),
    }]}))
    .unwrap();
    let entry = &selection.resources[0];
    let error = http::with_fixture(
        Box::new(|_, _| Err(http::HttpError::for_status(400))),
        || entry.check_remote(),
    )
    .unwrap_err();
    assert_eq!(error.code, "invalid_config");
    assert_eq!(error.message, gmail::SIGN_IN_EXPIRED);

    let named = super::super::named(entry, error);
    assert_eq!(
        named.message,
        "work-mail (gmail): Gmail sign-in expired or was revoked; sign in again"
    );
    assert_eq!(super::super::round_error(1, vec![named.clone()]), named);
    let other = Error::source("roadmap (notion): connected app returned HTTP 503");
    let summary = super::super::round_error(3, vec![named, other]);
    assert_eq!(summary.code, "source_unavailable");
    assert_eq!(
        summary.message,
        "3 selected resources could not be read: work-mail (gmail): Gmail sign-in expired or \
         was revoked; sign in again; roadmap (notion): connected app returned HTTP 503"
    );
}
