//! HTTP client over `wasi:http/outgoing-handler`, async or blocking; the host vets every address.

use crate::bindings::wasi::http::types::Method;
#[cfg(target_arch = "wasm32")]
use crate::bindings::wasi::http::{
    outgoing_handler,
    types::{
        ErrorCode, Fields, IncomingBody, OutgoingBody, OutgoingRequest, RequestOptions, Scheme,
    },
};
use std::time::Duration;
#[cfg(target_arch = "wasm32")]
use wstd::io::{AsyncInputStream, AsyncOutputStream, AsyncPollable, AsyncRead, AsyncWrite};

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The host's outbound guard refused the address; its text is fixed by plugins.md.
    Denied,
    Dns(String),
    Refused,
    Timeout,
    Tls,
    InvalidUrl,
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Denied => f.write_str("target address is not allowed"),
            Error::Dns(d) => write!(f, "DNS lookup failed: {d}"),
            Error::Refused => f.write_str("connection refused"),
            Error::Timeout => f.write_str("timeout"),
            Error::Tls => f.write_str("TLS error"),
            Error::InvalidUrl => f.write_str("not a valid URL"),
            Error::Other(t) => f.write_str(t),
        }
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<String> {
        let (_, v) = self
            .headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))?;
        Some(String::from_utf8_lossy(v).into_owned())
    }
}

pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout: Duration,
    /// Response bytes kept; the rest is drained and dropped.
    pub body_cap: usize,
    /// The whole exchange, response body included; a dripping server cannot outlast it.
    pub deadline: Option<Duration>,
    /// Kept as a monotonic end, so a request queued before it is sent cannot outlive it.
    pub budget: Option<crate::rt::Budget>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Request {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: Duration::from_secs(60),
            body_cap: 32 << 20,
            deadline: None,
            budget: None,
        }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }
    /// Connect, first byte and between bytes all use this value.
    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }
    /// Bounds the whole exchange from the send; it only tightens: a longer one set later is ignored.
    pub fn deadline(mut self, d: Duration) -> Self {
        self.deadline = Some(self.deadline.map_or(d, |old| old.min(d)));
        self
    }
    /// Ends the request with the budget, and no later than any deadline already set.
    pub fn budget(mut self, b: &crate::rt::Budget) -> Self {
        self.budget = Some(match self.budget {
            Some(old) if old.remaining() < b.remaining() => old,
            _ => *b,
        });
        self
    }
    pub fn body_cap(mut self, cap: usize) -> Self {
        self.body_cap = cap;
        self
    }

    /// Blocks until the response; not callable inside [`crate::rt::block_on`] (use `send_async`).
    pub fn send(self) -> Result<Response, Error> {
        crate::rt::block_on(self.send_async())
    }

    /// Dropping the future before it resolves abandons the request: the host drops its connection.
    pub async fn send_async(self) -> Result<Response, Error> {
        match self.limit() {
            Some(d) if d.is_zero() => Err(Error::Timeout),
            Some(d) => crate::rt::timeout(d, self.exchange())
                .await
                .unwrap_or(Err(Error::Timeout)),
            None => self.exchange().await,
        }
    }

    fn limit(&self) -> Option<Duration> {
        let left = self.budget.map(|b| b.remaining());
        match (self.deadline, left) {
            (Some(d), Some(l)) => Some(d.min(l)),
            (d, l) => d.or(l),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn exchange(self) -> Result<Response, Error> {
        unreachable!("needs the plugin host (wasm32-wasip2)")
    }

    #[cfg(target_arch = "wasm32")]
    async fn exchange(self) -> Result<Response, Error> {
        let (scheme, rest) = self.url.split_once("://").ok_or(Error::InvalidUrl)?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "https" => Scheme::Https,
            "http" => Scheme::Http,
            _ => return Err(Error::InvalidUrl),
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_owned()),
            Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
            None => (rest, "/".to_owned()),
        };
        if authority.is_empty() {
            return Err(Error::InvalidUrl);
        }
        let fields = Fields::new();
        for (n, v) in &self.headers {
            fields
                .append(n, v.as_bytes())
                .map_err(|e| Error::Other(format!("header {n}: {e:?}")))?;
        }
        // A known length, so receivers that refuse chunked bodies still accept it.
        if !self.body.is_empty() {
            let len = self.body.len().to_string().into_bytes();
            fields
                .append("content-length", &len)
                .map_err(|e| Error::Other(format!("content-length: {e:?}")))?;
        }
        let req = OutgoingRequest::new(fields);
        let bad = |_| Error::InvalidUrl;
        req.set_method(&self.method).map_err(bad)?;
        req.set_scheme(Some(&scheme)).map_err(bad)?;
        req.set_authority(Some(authority)).map_err(bad)?;
        req.set_path_with_query(Some(&path)).map_err(bad)?;
        let out = req.body().map_err(|_| Error::Other("body taken".into()))?;
        let opts = RequestOptions::new();
        let ns = self.timeout.as_nanos() as u64;
        let _ = opts.set_connect_timeout(Some(ns));
        let _ = opts.set_first_byte_timeout(Some(ns));
        let _ = opts.set_between_bytes_timeout(Some(ns));
        let fut = outgoing_handler::handle(req, Some(opts)).map_err(map_code)?;
        // A server may answer and close before the upload ends, and a failed request closes the
        // body stream too: the response, or the request's own error, is what the caller gets.
        let _ = write_body(&out, &self.body).await;
        let _ = OutgoingBody::finish(out, None);
        AsyncPollable::new(fut.subscribe()).wait_for().await;
        let resp = fut
            .get()
            .ok_or_else(|| Error::Other("response not ready".into()))?
            .map_err(|_| Error::Other("response taken".into()))?
            .map_err(map_code)?;
        let status = resp.status();
        let headers = resp.headers().entries();
        let incoming = resp
            .consume()
            .map_err(|_| Error::Other("body taken".into()))?;
        let body = read_body(&incoming, self.body_cap).await?;
        IncomingBody::finish(incoming);
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

#[cfg(target_arch = "wasm32")]
async fn write_body(out: &OutgoingBody, body: &[u8]) -> Result<(), Error> {
    if body.is_empty() {
        return Ok(());
    }
    let mut stream = AsyncOutputStream::new(
        out.write()
            .map_err(|_| Error::Other("body stream".into()))?,
    );
    let write = |e: std::io::Error| Error::Other(format!("write: {e}"));
    stream.write_all(body).await.map_err(write)?;
    stream.flush().await.map_err(write)
}

#[cfg(target_arch = "wasm32")]
async fn read_body(incoming: &IncomingBody, cap: usize) -> Result<Vec<u8>, Error> {
    let mut stream = AsyncInputStream::new(
        incoming
            .stream()
            .map_err(|_| Error::Other("body stream".into()))?,
    );
    let (mut body, mut buf) = (Vec::new(), vec![0; 64 * 1024]);
    loop {
        match stream.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                let room = cap.saturating_sub(body.len());
                body.extend_from_slice(&buf[..n.min(room)]);
            }
            Err(e) => return Err(Error::Other(format!("read: {e}"))),
        }
    }
    Ok(body)
}

#[cfg(target_arch = "wasm32")]
fn map_code(code: ErrorCode) -> Error {
    match code {
        ErrorCode::HttpRequestDenied | ErrorCode::DestinationIpProhibited => Error::Denied,
        ErrorCode::DnsError(p) => Error::Dns(p.rcode.unwrap_or_else(|| "lookup failed".into())),
        ErrorCode::DnsTimeout => Error::Dns("timeout".into()),
        ErrorCode::DestinationNotFound => Error::Dns("not found".into()),
        ErrorCode::ConnectionRefused => Error::Refused,
        ErrorCode::ConnectionTimeout
        | ErrorCode::ConnectionReadTimeout
        | ErrorCode::HttpResponseTimeout => Error::Timeout,
        ErrorCode::TlsProtocolError
        | ErrorCode::TlsCertificateError
        | ErrorCode::TlsAlertReceived(_) => Error::Tls,
        ErrorCode::HttpRequestUriInvalid => Error::InvalidUrl,
        other => Error::Other(format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::Request;
    use crate::bindings::wasi::http::types::Method;
    use crate::rt::Budget;
    use std::time::Duration;

    #[test]
    fn budget_is_counted_from_its_creation() {
        let b = Budget::new(Duration::from_millis(200));
        let r = Request::new(Method::Get, "http://h/").budget(&b);
        std::thread::sleep(Duration::from_millis(50));
        assert!(r.limit().unwrap() <= Duration::from_millis(150));
        let r = r.deadline(Duration::from_millis(10));
        assert_eq!(r.limit(), Some(Duration::from_millis(10)));
        let r = r.budget(&Budget::new(Duration::from_secs(60)));
        assert!(r.limit().unwrap() <= Duration::from_millis(10));
        let gone = Budget::new(Duration::ZERO);
        assert_eq!(
            Request::new(Method::Get, "http://h/").budget(&gone).limit(),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn denied_text() {
        assert_eq!(
            super::Error::Denied.to_string(),
            "target address is not allowed"
        );
    }
}
