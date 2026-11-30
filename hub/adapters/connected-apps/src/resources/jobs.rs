//! Reads status receipts for selected media requests.

use serde_json::{Value, json};
use timneh_adapter_kit::{Error, Kind};

use super::Snapshot;
use crate::http;

pub(super) const KINDS: &[&str] = &["higgsfield-job", "fal-job"];

pub(super) fn validate(kind: &str, id: &str, credential: &Value) -> Result<(), Error> {
    Job::parse(kind, id)?;
    key(credential)?;
    Ok(())
}

fn key(credential: &Value) -> Result<&str, Error> {
    credential["token"]
        .as_str()
        .filter(|key| !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()))
        .ok_or_else(|| Error::config("The media credential file requires an API key in token"))
}

pub(super) fn fetch(kind: &str, id: &str, credential: &Value) -> Result<Snapshot, Error> {
    let job = Job::parse(kind, id)?;
    let key = key(credential)?;
    let query = match job.provider {
        Provider::Higgsfield => &[][..],
        Provider::Fal => &[("logs", "0")],
    };
    let response = http::get_headers(&job.url, &[("Authorization", &format!("Key {key}"))], query)
        .map_err(|error| Error::source(error.to_string()))?;
    job.snapshot(&response)
}

enum Provider {
    Higgsfield,
    Fal,
}

struct Job<'a> {
    provider: Provider,
    request_id: &'a str,
    url: String,
}

impl<'a> Job<'a> {
    fn parse(kind: &str, id: &'a str) -> Result<Self, Error> {
        match kind {
            "higgsfield-job" if uuid(id) => Ok(Self {
                provider: Provider::Higgsfield,
                request_id: id,
                url: format!("https://api.higgsfield.ai/requests/{id}/status"),
            }),
            "fal-job" => {
                let mut segments = id.split('/');
                match (
                    segments.next(),
                    segments.next(),
                    segments.next(),
                    segments.next(),
                ) {
                    (Some(owner), Some(model), Some(request_id), None)
                        if slug(owner) && slug(model) && uuid(request_id) =>
                    {
                        Ok(Self {
                            provider: Provider::Fal,
                            request_id,
                            url: format!(
                                "https://queue.fal.run/{owner}/{model}/requests/{request_id}/status"
                            ),
                        })
                    }
                    _ => Err(Error::config(
                        "Queue job ID must use owner/model/request-uuid",
                    )),
                }
            }
            _ => Err(Error::config("Media job ID must be a request UUID")),
        }
    }

    fn snapshot(&self, response: &Value) -> Result<Snapshot, Error> {
        let invalid = || Error::source("Provider returned an invalid media job status");
        if !response["request_id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(self.request_id))
        {
            return Err(invalid());
        }

        let status = match (&self.provider, response["status"].as_str()) {
            (Provider::Fal, Some("IN_QUEUE")) | (Provider::Higgsfield, Some("queued")) => "queued",
            (Provider::Fal, Some("IN_PROGRESS")) | (Provider::Higgsfield, Some("in_progress")) => {
                "in progress"
            }
            (Provider::Fal, Some("COMPLETED"))
                if !response["error"].is_null() || !response["error_type"].is_null() =>
            {
                "finished with an error"
            }
            (Provider::Fal, Some("COMPLETED")) | (Provider::Higgsfield, Some("completed")) => {
                "completed"
            }
            (Provider::Higgsfield, Some("failed")) => "failed",
            (Provider::Higgsfield, Some("canceled")) => "canceled",
            (Provider::Higgsfield, Some("nsfw")) => "rejected by moderation",
            _ => return Err(invalid()),
        };

        let mut snapshot = Snapshot::new(Kind::Event, format!("Media job {status}"));
        snapshot.data = Some(json!({"status": status}));
        Ok(snapshot)
    }
}

fn slug(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-4000-8000-000000000001";

    #[test]
    fn derives_fixed_status_routes() {
        let job = Job::parse("higgsfield-job", ID).unwrap();
        assert_eq!(
            job.url,
            format!("https://api.higgsfield.ai/requests/{ID}/status")
        );
        let input = format!("owner/model/{ID}");
        let job = Job::parse("fal-job", &input).unwrap();
        assert_eq!(
            job.url,
            format!("https://queue.fal.run/owner/model/requests/{ID}/status")
        );
        for id in [
            format!("owner/model/variant/{ID}"),
            format!("owner/../{ID}"),
            format!("other.example/owner/model/{ID}"),
            format!("owner/model/{ID}?logs=1"),
        ] {
            assert!(Job::parse("fal-job", &id).is_err());
        }
    }

    #[test]
    fn only_copies_known_status_and_distinguishes_unsuccessful_completion() {
        let input = format!("owner/model/{ID}");
        let job = Job::parse("fal-job", &input).unwrap();
        let snapshot = job
            .snapshot(&json!({
                "request_id": ID,
                "status": "COMPLETED",
                "error": "private response",
                "logs": [{"message": "private runner log"}],
                "response_url": "https://example.com/private",
            }))
            .unwrap();
        assert_eq!(snapshot.text, "Media job finished with an error");
        assert_eq!(
            snapshot.data,
            Some(json!({"status": "finished with an error"}))
        );
        assert!(
            job.snapshot(&json!({"request_id": "another", "status": "COMPLETED"}))
                .is_err()
        );
        let job = Job::parse("higgsfield-job", ID).unwrap();
        let snapshot = job
            .snapshot(&json!({
                "request_id": ID,
                "status": "completed",
                "video": {"url": "https://example.com/private"},
            }))
            .unwrap();
        assert_eq!(snapshot.text, "Media job completed");
        assert_eq!(snapshot.data, Some(json!({"status": "completed"})));
    }
}
