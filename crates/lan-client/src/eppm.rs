//! HTTPS transport for the EPPM REST and Web Services connectors.
//!
//! The connectors in `sam_commands::eppm` build every request; this module only sends it. A
//! request that may change durable state and loses its answer (timeout after it left, a reset,
//! a cut-off body) is reported as `Indeterminate`, so the reviewed route reads back instead of
//! retrying. Redirects are not followed (a redirect could carry credentials to another host).
//! `SAM_EPPM_CA` may name a PEM file with the company's root certificate.

use reqwest::{Certificate, blocking::Client, redirect::Policy};
use sam_commands::eppm::{HttpRequest, HttpResponse, Method, Transport, TransportError};
use std::{env, io::Read, path::Path, time::Duration};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

pub struct HttpsTransport {
    http: Client,
}

impl HttpsTransport {
    pub fn new(timeout: Duration) -> Result<Self, String> {
        let mut builder = Client::builder().redirect(Policy::none()).timeout(timeout).connect_timeout(Duration::from_secs(30)).https_only(false);
        if let Some(path) = env::var_os("SAM_EPPM_CA") {
            let bytes = sam_compare::read_bounded(Path::new(&path))?;
            let certificate = Certificate::from_pem(&bytes).map_err(|_| "SAM_EPPM_CA must name a readable PEM certificate.")?;
            builder = builder.add_root_certificate(certificate);
        }
        Ok(Self { http: builder.build().map_err(|error| error.to_string())? })
    }
}

fn lost(request: &HttpRequest, message: String) -> TransportError {
    if request.durable { TransportError::Indeterminate(message) } else { TransportError::NotSent(message) }
}

impl Transport for HttpsTransport {
    fn send(&mut self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut builder = self.http.request(method, &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        if let Some(body) = &request.body {
            builder = builder.body(body.clone());
        }
        let response = match builder.send() {
            Ok(response) => response,
            Err(error) if error.is_connect() || error.is_builder() => return Err(TransportError::NotSent(error.without_url().to_string())),
            Err(error) => return Err(lost(request, error.without_url().to_string())),
        };
        let status = response.status().as_u16();
        let headers = response
.headers()
.iter()
.filter_map(|(name, value)| value.to_str().ok().map(|value| (name.as_str().to_owned(), value.to_owned())))
.collect();
        let mut body = Vec::new();
        response.take(MAX_BODY_BYTES + 1).read_to_end(&mut body).map_err(|error| lost(request, format!("the answer was cut off: {error}")))?;
        if body.len() as u64 > MAX_BODY_BYTES {
            return Err(lost(request, "the answer exceeds 64 MiB".into()));
        }
        Ok(HttpResponse { status, headers, body })
    }
}
