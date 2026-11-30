//! Synchronous, bounded requests to the adapters' fixed HTTPS endpoints.

use std::cell::Cell;
use std::fmt;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::http::{HeaderValue, Response, header};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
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
    too_large: bool,
}

impl HttpError {
    const OTHER: Self = Self {
        status: None,
        too_large: false,
    };

    pub(crate) fn for_status(status: u16) -> Self {
        Self {
            status: Some(status),
            too_large: false,
        }
    }

    pub(crate) fn response_too_large() -> Self {
        Self {
            status: None,
            too_large: true,
        }
    }

    pub fn too_large(&self) -> bool {
        self.too_large
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status {
            Some(status) => write!(f, "connected app returned HTTP {status}"),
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

fn bounded<T>(request: ureq::RequestBuilder<T>) -> Result<ureq::RequestBuilder<T>, HttpError> {
    DEADLINE.with(|deadline| {
        let Some(deadline) = deadline.get() else {
            return Ok(request);
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(HttpError::OTHER);
        }
        Ok(request
            .config()
            .timeout_global(Some(remaining.min(Duration::from_secs(20))))
            .build())
    })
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
    decode(bounded(set_headers(request, headers)?)?.call())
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

    response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => HttpError::response_too_large(),
            _ => HttpError::OTHER,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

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
