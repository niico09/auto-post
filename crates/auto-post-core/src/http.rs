//! HTTP transport abstraction. The runner depends on [`HttpClient`] only, so
//! tests inject fakes and the real transport ([`ReqwestClient`]) is swappable.

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use thiserror::Error;

pub use crate::manifest::HttpMethod;

/// Body of an outgoing request.
#[derive(Debug, Clone, PartialEq)]
pub enum RequestBody {
    /// Serialized as JSON (the transport may set `Content-Type: application/json`).
    Json(Value),
    /// Sent verbatim; headers control the content type.
    Text(String),
}

/// A fully resolved request, ready to send.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<RequestBody>,
}

/// A received response. Header names are stored lower-cased.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpResponse {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl HttpResponse {
    pub fn new(
        status: u16,
        headers: impl IntoIterator<Item = (String, String)>,
        body: impl Into<String>,
    ) -> Self {
        Self {
            status,
            headers: headers
                .into_iter()
                .map(|(name, value)| (name.to_ascii_lowercase(), value))
                .collect(),
            body: body.into(),
        }
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    /// Case-insensitive header lookup.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// All response headers, names lower-cased.
    pub fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }

    pub fn body_text(&self) -> &str {
        &self.body
    }

    /// Parses the body as JSON.
    pub fn json_body(&self) -> Result<Value, serde_json::Error> {
        serde_json::from_str(&self.body)
    }
}

/// Transport-level failure (no response was obtained).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum HttpError {
    #[error("request to `{url}` failed: {message}")]
    Transport { url: String, message: String },
}

/// Header names whose values may carry credentials.
pub const SENSITIVE_HEADERS: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];

/// True when `name` is a header whose value must never be logged or reported.
pub fn is_sensitive_header(name: &str) -> bool {
    SENSITIVE_HEADERS
        .iter()
        .any(|sensitive| name.eq_ignore_ascii_case(sensitive))
}

/// Masks credential header values as `***`; returns other values verbatim.
pub fn mask_header_value<'a>(name: &str, value: &'a str) -> &'a str {
    if is_sensitive_header(name) {
        "***"
    } else {
        value
    }
}

/// Sends requests. Implementations must not interpret status codes: any
/// received response, including 4xx/5xx, is `Ok`.
#[async_trait]
pub trait HttpClient: Send + Sync {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, HttpError>;
}

/// Request timeout applied by [`ReqwestClient::default`].
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Production [`HttpClient`] backed by `reqwest`.
///
/// `Default` applies [`DEFAULT_TIMEOUT`] to the whole request (connect,
/// send and body), so a stalled server surfaces as [`HttpError::Transport`]
/// instead of hanging a workflow forever.
#[derive(Debug, Clone)]
pub struct ReqwestClient {
    client: reqwest::Client,
}

impl ReqwestClient {
    /// Wraps a preconfigured client (its own timeout settings apply).
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Builds a client that aborts any request exceeding `timeout`.
    pub fn with_timeout(timeout: Duration) -> Result<Self, HttpError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|error| HttpError::Transport {
                url: String::new(),
                message: format!("cannot build HTTP client: {error}"),
            })?;
        Ok(Self { client })
    }
}

impl Default for ReqwestClient {
    fn default() -> Self {
        Self::with_timeout(DEFAULT_TIMEOUT).expect("default HTTP client configuration is valid")
    }
}

fn to_reqwest(method: HttpMethod) -> reqwest::Method {
    match method {
        HttpMethod::Get => reqwest::Method::GET,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
        HttpMethod::Head => reqwest::Method::HEAD,
        HttpMethod::Options => reqwest::Method::OPTIONS,
    }
}

#[async_trait]
impl HttpClient for ReqwestClient {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let transport = |error: reqwest::Error| HttpError::Transport {
            url: request.url.clone(),
            message: error.to_string(),
        };
        let mut builder = self
            .client
            .request(to_reqwest(request.method), &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = &request.body {
            builder = match body {
                RequestBody::Json(value) => builder.json(value),
                RequestBody::Text(text) => builder.body(text.clone()),
            };
        }
        let response = builder.send().await.map_err(transport)?;
        let status = response.status().as_u16();
        let headers = response.headers().iter().map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        });
        let headers: Vec<_> = headers.collect();
        let body = response.text().await.map_err(transport)?;
        Ok(HttpResponse::new(status, headers, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_lookup_is_case_insensitive() {
        let response = HttpResponse::new(200, [("X-Token".to_owned(), "abc".to_owned())], "{}");
        assert_eq!(response.header("x-token"), Some("abc"));
        assert_eq!(response.header("X-TOKEN"), Some("abc"));
        assert_eq!(response.header("other"), None);
    }

    #[test]
    fn default_timeout_is_thirty_seconds() {
        assert_eq!(DEFAULT_TIMEOUT, Duration::from_secs(30));
        let _ = ReqwestClient::default();
    }

    #[tokio::test]
    async fn stalled_server_times_out_as_transport_error() {
        // Accepts the connection but never answers.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let client = ReqwestClient::with_timeout(Duration::from_millis(150)).unwrap();
        let request = HttpRequest {
            method: HttpMethod::Get,
            url: url.clone(),
            headers: BTreeMap::new(),
            body: None,
        };
        let error = client.send(request).await.unwrap_err();
        assert!(matches!(&error, HttpError::Transport { url: u, .. } if *u == url));
        drop(listener);
    }

    #[test]
    fn json_body_parses_or_errors() {
        assert!(HttpResponse::new(200, [], r#"{"a":1}"#).json_body().is_ok());
        assert!(HttpResponse::new(200, [], "not json").json_body().is_err());
    }

    #[test]
    fn headers_are_exposed_lower_cased() {
        let response = HttpResponse::new(200, [("X-Token".to_owned(), "abc".to_owned())], "");
        assert_eq!(
            response.headers().get("x-token").map(String::as_str),
            Some("abc")
        );
    }

    #[test]
    fn sensitive_headers_are_detected_case_insensitively_and_masked() {
        assert!(is_sensitive_header("Authorization"));
        assert!(is_sensitive_header("SET-COOKIE"));
        assert!(!is_sensitive_header("X-Trace"));
        assert_eq!(mask_header_value("Cookie", "sid=1"), "***");
        assert_eq!(mask_header_value("X-Trace", "abc"), "abc");
    }

    #[test]
    fn options_method_maps_to_reqwest_options() {
        assert_eq!(to_reqwest(HttpMethod::Options), reqwest::Method::OPTIONS);
    }

    /// Minimal one-shot HTTP server: answers one request and returns the
    /// received head and body for assertions.
    fn serve_once() -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0u8; 8192];
            let mut read = 0usize;
            loop {
                let n = stream.read(&mut buffer[read..]).unwrap();
                if n == 0 {
                    break;
                }
                read += n;
                let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let head = &text[..head_end];
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if read >= head_end + 4 + length {
                        break;
                    }
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
            String::from_utf8_lossy(&buffer[..read]).into_owned()
        });
        (url, handle)
    }

    #[tokio::test]
    async fn text_and_json_bodies_are_sent_as_declared() {
        let (url, server) = serve_once();
        ReqwestClient::default()
            .send(HttpRequest {
                method: HttpMethod::Post,
                url: url.clone(),
                headers: BTreeMap::from([("Content-Type".to_owned(), "text/plain".to_owned())]),
                body: Some(RequestBody::Text("hello raw".to_owned())),
            })
            .await
            .unwrap();
        let received = server.join().unwrap();
        assert!(received
            .to_ascii_lowercase()
            .contains("content-type: text/plain"));
        assert!(received.ends_with("hello raw"));

        let (url, server) = serve_once();
        ReqwestClient::default()
            .send(HttpRequest {
                method: HttpMethod::Post,
                url,
                headers: BTreeMap::new(),
                body: Some(RequestBody::Json(serde_json::json!({"a": 1}))),
            })
            .await
            .unwrap();
        let received = server.join().unwrap();
        assert!(received
            .to_ascii_lowercase()
            .contains("content-type: application/json"));
        assert!(received.ends_with("{\"a\":1}"));
    }
}
