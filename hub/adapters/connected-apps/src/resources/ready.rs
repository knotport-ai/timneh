//! The setup report (`ready`): what the owner still has to prepare for each
//! connected app, by name only. It reads the selection file and the shape of
//! each credential file, never a provider's data, and returns no resource
//! IDs, paths or credential values. With `verify`, it also asks Google once
//! per saved Google sign-in whether that sign-in still works; no mail, event
//! or file is read.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{CONNECTORS, Entry, Selection, connector};
use crate::{LoadProblem, gmail, http, load_private_json, private_file};

#[derive(Default, Deserialize)]
struct Input {
    #[serde(default)]
    config: Settings,
    #[serde(default)]
    verify: bool,
}

/// The source settings, read leniently: setup asks before they are complete.
#[derive(Default, Deserialize)]
struct Settings {
    sources_file: Option<String>,
    connectors: Option<Vec<String>>,
}

/// One credential file's state, from worst to best.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Credential {
    Missing,
    Unreadable,
    Invalid,
    Expired,
    Ok,
}

impl Credential {
    fn word(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
            Self::Ok => "ok",
        }
    }

    /// The app's state when this is its worst credential.
    fn app_state(self) -> &'static str {
        match self {
            Self::Missing => "missing_credentials",
            Self::Unreadable => "unreadable_credentials",
            Self::Invalid => "invalid_credentials",
            Self::Expired => "expired_credentials",
            Self::Ok => "ready",
        }
    }
}

struct Checked<'a> {
    entry: &'a Entry,
    credential: Credential,
    private: Option<bool>,
    verified: Option<bool>,
    /// The adapter's own words for an invalid entry, such as a malformed
    /// resource ID or a credential without its required fields.
    detail: Option<String>,
}

/// Answers the `ready` call. Problems with the input are part of the report,
/// so the caller can show every missing piece at once.
pub(super) fn report(input: &Value) -> Value {
    let input: Input = match serde_json::from_value(input.clone()) {
        Ok(input) => input,
        Err(_) => {
            return json!({
                "selection": "invalid",
                "detail": "The settings must name sources_file and connectors",
                "apps": [],
                "ready": false,
            });
        }
    };
    let enabled = match enabled(input.config.connectors.as_deref()) {
        Ok(enabled) => enabled,
        Err(detail) => {
            return json!({
                "selection": "invalid", "detail": detail, "apps": [], "ready": false,
            });
        }
    };
    let mut out = serde_json::Map::new();
    let selection = match input.config.sources_file.as_deref() {
        None => {
            out.insert("selection".into(), json!("not_set"));
            None
        }
        Some(path) => match load_private_json(path) {
            Err(problem) => {
                let word = match problem {
                    LoadProblem::Missing => "missing",
                    LoadProblem::InvalidJson | LoadProblem::NotAbsolute => "invalid",
                    LoadProblem::Unreadable(_) | LoadProblem::TooLarge => "unreadable",
                };
                out.insert("selection".into(), json!(word));
                None
            }
            Ok(value) => {
                if let Some(private) = private_file(path) {
                    out.insert("private".into(), json!(private));
                }
                match Selection::parse(value) {
                    Ok(selection) => {
                        out.insert("selection".into(), json!("ok"));
                        Some(selection)
                    }
                    Err(detail) => {
                        out.insert("selection".into(), json!("invalid"));
                        out.insert("detail".into(), json!(detail));
                        None
                    }
                }
            }
        },
    };
    let mut checked: Vec<Checked> = selection
        .as_ref()
        .map(|selection| selection.resources.iter().map(check).collect())
        .unwrap_or_default();
    if input.verify {
        verify(&mut checked);
    }
    let apps = apps(&checked, enabled.as_ref());
    let ready = selection.is_some()
        && apps.iter().any(|app| app["state"] == "ready")
        && apps
            .iter()
            .filter(|app| app["enabled"] == true)
            .all(|app| matches!(app["state"].as_str(), Some("ready" | "no_resources")));
    out.insert("resources".into(), json!(checked.len()));
    out.insert("apps".into(), Value::Array(apps));
    out.insert("ready".into(), json!(ready));
    Value::Object(out)
}

/// The connectors the settings enable; `None` enables every app.
fn enabled(list: Option<&[String]>) -> Result<Option<BTreeSet<&'static str>>, String> {
    let Some(list) = list else {
        return Ok(None);
    };
    let mut enabled = BTreeSet::new();
    for name in list {
        let known = CONNECTORS
            .iter()
            .find(|known| **known == name.as_str())
            .ok_or("The connectors setting names an unknown app")?;
        enabled.insert(*known);
    }
    if enabled.is_empty() {
        return Err("Enable at least one connector".into());
    }
    Ok(Some(enabled))
}

fn check(entry: &Entry) -> Checked<'_> {
    let mut detail = None;
    let credential = match load_private_json(&entry.credential_file) {
        Err(LoadProblem::Missing) => Credential::Missing,
        Err(LoadProblem::Unreadable(_) | LoadProblem::TooLarge) => Credential::Unreadable,
        Err(LoadProblem::InvalidJson | LoadProblem::NotAbsolute) => Credential::Invalid,
        Ok(_) => match entry.check_local() {
            Ok(()) => Credential::Ok,
            Err(error) => {
                detail = Some(error.message);
                Credential::Invalid
            }
        },
    };
    let private = match credential {
        Credential::Missing => None,
        _ => private_file(&entry.credential_file),
    };
    Checked {
        entry,
        credential,
        private,
        verified: None,
        detail,
    }
}

/// Whether a resource reads with a Google authorized-user sign-in, which can
/// be checked by refreshing it.
fn google_sign_in(entry: &Entry) -> bool {
    entry.kind == "gmail-label" || entry.kind.starts_with("google-")
}

/// Refreshes each distinct Google sign-in once. Google answers a refresh
/// token that expired or was revoked, or a deleted client, with 400 or 401.
/// Another failure leaves the credential unverified.
fn verify(checked: &mut [Checked]) {
    let mut results: BTreeMap<String, Option<bool>> = BTreeMap::new();
    for item in checked.iter_mut() {
        if item.credential != Credential::Ok || !google_sign_in(item.entry) {
            continue;
        }
        let path = item.entry.credential_file.clone();
        let accepted = *results.entry(path).or_insert_with(|| refresh(item.entry));
        match accepted {
            Some(true) => item.verified = Some(true),
            Some(false) => item.credential = Credential::Expired,
            None => item.verified = Some(false),
        }
    }
}

fn refresh(entry: &Entry) -> Option<bool> {
    let credential = load_private_json(&entry.credential_file).ok()?;
    if credential["type"] != "authorized_user" {
        // An access token file is checked only by collecting.
        return None;
    }
    let field = |name: &str| credential[name].as_str().unwrap_or_default();
    let answer = http::form(
        gmail::TOKEN_URL,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", field("client_id")),
            ("client_secret", field("client_secret")),
            ("refresh_token", field("refresh_token")),
        ],
    );
    match answer {
        Ok(value) => Some(
            value["access_token"]
                .as_str()
                .is_some_and(|t| !t.is_empty()),
        ),
        Err(error) if matches!(error.status, Some(400 | 401)) => Some(false),
        Err(_) => None,
    }
}

fn apps(checked: &[Checked], enabled: Option<&BTreeSet<&'static str>>) -> Vec<Value> {
    let mut by_app: BTreeMap<&'static str, Vec<&Checked>> = BTreeMap::new();
    for item in checked {
        if let Some(app) = connector(&item.entry.kind) {
            by_app.entry(app).or_default().push(item);
        }
    }
    CONNECTORS
        .iter()
        .filter(|app| by_app.contains_key(*app) || enabled.is_some_and(|set| set.contains(*app)))
        .map(|app| {
            let items = by_app.get(app).map(Vec::as_slice).unwrap_or_default();
            let on = enabled.is_none_or(|set| set.contains(app));
            let state = if !on {
                "not_enabled"
            } else if items.is_empty() {
                "no_resources"
            } else {
                items
                    .iter()
                    .map(|item| item.credential)
                    .min()
                    .unwrap_or(Credential::Ok)
                    .app_state()
            };
            let resources: Vec<Value> = items
                .iter()
                .map(|item| {
                    let mut resource = json!({
                        "name": item.entry.name,
                        "kind": item.entry.kind,
                        "credential": item.credential.word(),
                    });
                    if let Some(private) = item.private {
                        resource["private"] = json!(private);
                    }
                    if let Some(verified) = item.verified {
                        resource["verified"] = json!(verified);
                    }
                    if let Some(detail) = &item.detail {
                        resource["detail"] = json!(detail);
                    }
                    resource
                })
                .collect();
            json!({"connector": app, "enabled": on, "state": state, "resources": resources})
        })
        .collect()
}

#[cfg(test)]
#[path = "ready_tests.rs"]
mod tests;
