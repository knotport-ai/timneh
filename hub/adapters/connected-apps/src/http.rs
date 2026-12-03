//! Synchronous, bounded requests to the adapters' fixed HTTPS endpoints.

use std::cell::Cell;
use std::fmt;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::http::{HeaderValue, Response, header};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ERROR_BYTES: u64 = 16 * 1024;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::WebPki)
                .build(),
        )
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
});

#[derive(Debug)]
pub struct HttpError {
    pub status: Option<u16>,
    pub(crate) reason: Option<String>,
    pub(crate) retry_after: Option<Duration>,
    too_large: bool,
}

impl HttpError {
    pub(super) const OTHER: Self = Self {
        status: None,
        reason: None,
        retry_after: None,
        too_large: false,
    };

    pub(crate) fn for_status(status: u16) -> Self {
        Self {
            status: Some(status),
            ..Self::OTHER
        }
    }

    pub(crate) fn response_too_large() -> Self {
        Self {
            too_large: true,
            ..Self::OTHER
        }
    }

    pub fn too_large(&self) -> bool {
        self.too_large
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status {
            Some(status) => {
                write!(f, "connected app returned HTTP {status}")?;
                if let Some(reason) = &self.reason {
                    write!(f, " ({reason})")?;
                }
                Ok(())
            }
            None if self.too_large() => f.write_str("connected app response exceeds size limit"),
            None => f.write_str("connected app request failed or returned an invalid response"),
        }
    }
}

impl std::error::Error for HttpError {}

thread_local! {
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn with_deadline<T>(deadline: Instant, run: impl FnOnce() -> T) -> T {
    DEADLINE.with(|current| {
        let previous = current.replace(Some(deadline));
        let result = run();
        current.set(previous);
        result
    })
}

pub(super) fn remaining_time() -> Option<Duration> {
    DEADLINE
        .get()
        .map(|deadline| deadline.saturating_duration_since(Instant::now()))
}

pub(super) fn finish_deadline() {
    if DEADLINE.get().is_some() {
        DEADLINE.set(Some(Instant::now()));
    }
}

fn bounded<T>(request: ureq::RequestBuilder<T>) -> Result<ureq::RequestBuilder<T>, HttpError> {
    let Some(remaining) = remaining_time() else {
        return Ok(request);
    };
    if remaining.is_zero() {
        return Err(HttpError::OTHER);
    }
    Ok(request
        .config()
        .timeout_global(Some(remaining.min(Duration::from_secs(20))))
        .build())
}

#[cfg(test)]
type Fixture = Box<dyn FnMut(&str, &[(&str, &str)]) -> Result<Value, HttpError>>;

#[cfg(test)]
thread_local! {
    static FIXTURE: std::cell::RefCell<Option<Fixture>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn with_fixture<T>(fixture: Fixture, run: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FIXTURE.with(|slot| slot.replace(None));
        }
    }
    assert!(FIXTURE.with(|slot| slot.replace(Some(fixture))).is_none());
    let _reset = Reset;
    run()
}

#[cfg(test)]
fn fixture(url: &str, query: &[(&str, &str)]) -> Option<Result<Value, HttpError>> {
    FIXTURE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map(|handler| handler(url, query))
    })
}

pub fn get(url: &str, bearer: &str, query: &[(&str, &str)]) -> Result<Value, HttpError> {
    get_headers(
        url,
        &[("Authorization", &format!("Bearer {bearer}"))],
        query,
    )
}

pub(crate) fn get_headers(
    url: &str,
    headers: &[(&str, &str)],
    query: &[(&str, &str)],
) -> Result<Value, HttpError> {
    #[cfg(test)]
    if let Some(response) = fixture(url, query) {
        return response;
    }
    let request = AGENT.get(url).query_pairs(query.iter().copied());
    let response = bounded(set_headers(request, headers)?)?.call();
    if url.starts_with("https://gmail.googleapis.com/") {
        return decode_gmail(response);
    }
    decode(response)
}

pub(crate) fn get_text(
    url: &str,
    bearer: &str,
    query: &[(&str, &str)],
) -> Result<String, HttpError> {
    let response = bounded(
        AGENT
            .get(url)
            .header(
                header::AUTHORIZATION,
                sensitive(&format!("Bearer {bearer}"))?,
            )
            .query_pairs(query.iter().copied()),
    )?
    .call();
    String::from_utf8(response_bytes(response)?).map_err(|_| HttpError::OTHER)
}

pub(crate) fn post_json(
    url: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> Result<Value, HttpError> {
    let request = AGENT.post(url).content_type("application/json");
    let body = serde_json::to_vec(body).map_err(|_| HttpError::OTHER)?;
    decode(bounded(set_headers(request, headers)?)?.send(&body))
}

fn set_headers<T>(
    mut request: ureq::RequestBuilder<T>,
    headers: &[(&str, &str)],
) -> Result<ureq::RequestBuilder<T>, HttpError> {
    for &(name, value) in headers {
        request = request.header(name, sensitive(value)?);
    }
    Ok(request)
}

pub fn post(url: &str, bearer: &str, query: &[(&str, &str)]) -> Result<Value, HttpError> {
    #[cfg(test)]
    if let Some(response) = fixture(url, query) {
        return response;
    }
    decode(
        bounded(
            AGENT
                .post(url)
                .header(
                    header::AUTHORIZATION,
                    sensitive(&format!("Bearer {bearer}"))?,
                )
                .query_pairs(query.iter().copied()),
        )?
        .send_empty(),
    )
}

pub fn form(url: &str, fields: &[(&str, &str)]) -> Result<Value, HttpError> {
    #[cfg(test)]
    if let Some(response) = fixture(url, fields) {
        return response;
    }
    decode(bounded(AGENT.post(url))?.send_form(fields.iter().copied()))
}

fn sensitive(value: &str) -> Result<HeaderValue, HttpError> {
    let mut value = HeaderValue::from_str(value).map_err(|_| HttpError::OTHER)?;
    value.set_sensitive(true);
    Ok(value)
}

fn decode(response: Result<Response<ureq::Body>, ureq::Error>) -> Result<Value, HttpError> {
    serde_json::from_slice(&response_bytes(response)?).map_err(|_| HttpError::OTHER)
}

fn response_bytes(
    response: Result<Response<ureq::Body>, ureq::Error>,
) -> Result<Vec<u8>, HttpError> {
    let mut response = response.map_err(|_| HttpError::OTHER)?;
    let status = response.status();
    if !status.is_success() {
        return Err(HttpError::for_status(status.as_u16()));
    }
    read_body(response.body_mut(), MAX_RESPONSE_BYTES)
}

fn decode_gmail(response: Result<Response<ureq::Body>, ureq::Error>) -> Result<Value, HttpError> {
    let mut response = response.map_err(|_| HttpError::OTHER)?;
    let status = response.status();
    if status.is_success() {
        return decode(Ok(response));
    }
    let mut error = HttpError::for_status(status.as_u16());
    error.retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .map(|value| Duration::from_secs(value.parse().unwrap_or(u64::MAX)));
    error.reason = read_body(response.body_mut(), MAX_ERROR_BYTES)
        .ok()
        .and_then(|body| error_reason(&body));
    Err(error)
}

fn read_body(body: &mut ureq::Body, limit: u64) -> Result<Vec<u8>, HttpError> {
    body.with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => HttpError::response_too_large(),
            _ => HttpError::OTHER,
        })
}

fn error_reason(body: &[u8]) -> Option<String> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let error = &body["error"];
    let reasons = error["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["reason"].as_str());
    let mut safe_reason = None;
    for reason in reasons.chain(error["status"].as_str()) {
        match reason {
            "rateLimitExceeded" | "userRateLimitExceeded" => return Some(reason.to_owned()),
            "accessNotConfigured"
            | "authError"
            | "badRequest"
            | "dailyLimitExceeded"
            | "domainPolicy"
            | "forbidden"
            | "insufficientPermissions"
            | "invalidArgument"
            | "notFound"
            | "quotaExceeded"
            | "backendError"
            | "INVALID_ARGUMENT"
            | "UNAUTHENTICATED"
            | "PERMISSION_DENIED"
            | "NOT_FOUND"
            | "RESOURCE_EXHAUSTED"
            | "INTERNAL"
            | "UNAVAILABLE" => {
                safe_reason.get_or_insert(reason);
            }
            _ => {}
        }
    }
    safe_reason.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_agent_sends_a_tls_handshake_on_loopback() {
        use std::io::Read;
        use std::net::TcpListener;

        let tls = AGENT.config().tls_config();
        assert!(matches!(tls.provider(), TlsProvider::Rustls));
        assert!(matches!(tls.root_certs(), RootCerts::WebPki));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        let response = AGENT
            .get(&url)
            .config()
            .timeout_global(Some(Duration::from_millis(500)))
            .build()
            .call();
        assert!(response.is_err());
        let (mut connection, _) = listener.accept().unwrap();
        connection.set_nonblocking(false).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut header = [0; 2];
        connection.read_exact(&mut header).unwrap();
        assert_eq!(header, [22, 3]); // TLS handshake record type and major version.
    }

    #[test]
    fn status_survives_without_response_content() {
        for status in [302, 401, 404, 429, 503] {
            let response = Response::builder()
                .status(status)
                .body(ureq::Body::builder().data("private response"))
                .unwrap();
            let error = decode(Ok(response)).unwrap_err();
            assert_eq!(error.status, Some(status));
            assert!(!error.too_large());
            assert_eq!(
                error.to_string(),
                format!("connected app returned HTTP {status}")
            );
        }
    }

    #[test]
    fn keeps_the_google_reason_and_numeric_retry_after() {
        let response = Response::builder()
            .status(403)
            .header(header::RETRY_AFTER, "5")
            .body(ureq::Body::builder().data(
                r#"{
                "error": {
                    "message": "private response",
                    "status": "PERMISSION_DENIED",
                    "errors": [
                        {"reason": "rateLimitExceeded", "message": "private detail"},
                        {"reason": "otherReason"}
                    ]
                }
            }"#,
            ))
            .unwrap();
        let error = decode_gmail(Ok(response)).unwrap_err();
        assert_eq!(error.reason.as_deref(), Some("rateLimitExceeded"));
        assert_eq!(error.retry_after, Some(Duration::from_secs(5)));
        assert_eq!(
            error.to_string(),
            "connected app returned HTTP 403 (rateLimitExceeded)"
        );
        assert!(!format!("{error:?}").contains("private"));
    }

    #[test]
    fn keeps_only_known_gmail_reasons_and_checks_every_error() {
        let body = serde_json::json!({"error": {
            "errors": [{"reason": "private_identifier"}, {"reason": "forbidden"}],
            "status": "PERMISSION_DENIED"
        }});
        assert_eq!(
            error_reason(body.to_string().as_bytes()).as_deref(),
            Some("forbidden")
        );
        let mut body = body;
        body["error"]["errors"][1]["reason"] = "userRateLimitExceeded".into();
        assert_eq!(
            error_reason(body.to_string().as_bytes()).as_deref(),
            Some("userRateLimitExceeded")
        );
        assert_eq!(
            error_reason(br#"{"error":{"status":"private_identifier"}}"#),
            None
        );
    }

    #[test]
    fn oversized_error_body_preserves_http_status() {
        let mut body = br#"{"error":{"status":"RESOURCE_EXHAUSTED"}}"#.to_vec();
        body.resize(MAX_ERROR_BYTES as usize + 1, b' ');
        let response = Response::builder()
            .status(429)
            .body(ureq::Body::builder().data(body))
            .unwrap();
        let error = decode_gmail(Ok(response)).unwrap_err();
        assert_eq!(error.status, Some(429));
        assert_eq!(error.reason, None);
        assert_eq!(error.retry_after, None);
        assert!(!error.too_large());
    }

    #[test]
    fn decodes_only_bounded_json() {
        let response = Response::new(ureq::Body::builder().data("{\"ok\":true}"));
        assert_eq!(
            decode(Ok(response)).unwrap(),
            serde_json::json!({"ok": true})
        );
        let response = Response::new(ureq::Body::builder().data("malformed private response"));
        let error = decode(Ok(response)).unwrap_err();
        assert_eq!(error.status, None);
        assert!(!error.too_large());
        assert!(!error.to_string().contains("private"));
        let response =
            Response::new(ureq::Body::builder().data(vec![b' '; MAX_RESPONSE_BYTES as usize + 1]));
        let error = decode(Ok(response)).unwrap_err();
        assert_eq!(error.status, None);
        assert!(error.too_large());
        assert_eq!(
            error.to_string(),
            "connected app response exceeds size limit"
        );
    }

    #[test]
    fn marks_valid_bearer_headers_sensitive() {
        assert!(sensitive("Bearer example").unwrap().is_sensitive());
        assert!(sensitive("Bearer invalid\nexample").is_err());
    }
}
