//!
//! Requests follow the release 26 endpoint pages: `POST /login?DatabaseName=` with `username`
//! and `password` headers for a session, or an `Authorization` header carrying an OAuth token;
//! reads are `GET /<object>?Fields=&Filter=&OrderBy=` returning a JSON array; create, update and
//! delete send a JSON array of objects. Everything that changes durable state goes through
//! `super::review`, never directly.
//!
//! cookie name and lifetime, `Bearer` as the OAuth scheme, the body of a DELETE (an array of
//! `{"ObjectId": n}`), the shape of the Create answer (ObjectIds), how JSON types are chosen for
//! values SAM holds as text (whole numbers for `...ObjectId` fields, booleans for `Is...`,
//! `...Flag` and `Use...` fields), and whether the server pages large reads (the endpoint pages
//! document no paging parameter; SAM reads the whole answer within 64 MiB).

use super::contract::{Error, HttpRequest, HttpResponse, JobPlan, JobReceipt, Method, ObjectRow, Operation, ProviderKind, ReadRequest, Remote, Transport, check_field};
use super::rest_catalog;
use serde_json::{Map, Value};
use std::time::Duration;

pub const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
/// Web Services and REST accept at most this many objects in one create or update call.
pub const MAX_OBJECTS_PER_CALL: usize = 1000;
const READ_RETRIES: usize = 2;
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub enum Auth {
    /// The `name=value` cookies of a `/login` session.
    Session(String),
    /// An OAuth access token, sent as `Authorization: Bearer`.
    Token(String),
}

pub struct RestSession<T: Transport> {
    transport: T,
    base: String,
    login_name: String,
    auth: Auth,
}

/// Percent-encodes a query value (RFC 3986 unreserved characters are kept).
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The REST base URL, such as `https://eppm.example.com/refws/restapi`. HTTPS is required except
/// for a loopback test server; credentials, queries and fragments in the URL are refused.
pub fn check_base(base: &str) -> Result<String, Error> {
    let base = base.trim().trim_end_matches('/');
    let rest = base
.strip_prefix("https://")
.or_else(|| base.strip_prefix("http://").filter(|rest| rest.starts_with("localhost") || rest.starts_with("127.0.0.1") || rest.starts_with("[::1]")))
.ok_or_else(|| Error::refused("Use the HTTPS address of the EPPM REST API, such as https://eppm.example.com/refws/restapi"))?;
    if rest.is_empty() || rest.contains(['@', '?', '#', ' ']) {
        return Err(Error::refused("The EPPM address must not hold a user name, query or fragment"));
    }
    Ok(base.to_owned())
}

fn status_error(response: &HttpResponse) -> Error {
    let text = String::from_utf8_lossy(&response.body[..response.body.len().min(2048)]).trim().to_owned();
    Error::Status { status: response.status, message: if text.is_empty() { "no details".into() } else { text } }
}

fn retry_after(response: &HttpResponse) -> Option<Duration> {
    if !matches!(response.status, 429 | 503) {
        return None;
    }
    let seconds = response.header("retry-after").next().and_then(|value| value.trim().parse::<u64>().ok()).unwrap_or(1);
    Some(Duration::from_secs(seconds).min(MAX_RETRY_AFTER))
}

/// Text SAM holds, as the JSON value EPPM expects (see the module note on unverified typing).
pub fn json_value(field: &str, value: Option<&str>) -> Value {
    let Some(text) = value else { return Value::Null };
    let boolean = field.starts_with("Is") || field.starts_with("Use") || field.ends_with("Flag");
    if boolean {
        match text {
            "true" | "Y" | "1" => return Value::Bool(true),
            "false" | "N" | "0" => return Value::Bool(false),
            _ => {}
        }
    }
    if (field == "ObjectId" || field.ends_with("ObjectId")) && let Ok(number) = text.parse::<i64>() {
        return Value::from(number);
    }
    Value::String(text.to_owned())
}

/// One JSON value as the exact text SAM keeps.
pub fn text_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        other => Some(other.to_string()),
    }
}

/// A JSON array of objects as rows.
pub fn rows(body: &[u8]) -> Result<Vec<ObjectRow>, Error> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(Error::parse("the answer exceeds 64 MiB"));
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    let value: Value = serde_json::from_slice(body).map_err(|error| Error::parse(error.to_string()))?;
    let items = match value {
        Value::Array(items) => items,
        Value::Object(object) => vec![Value::Object(object)],
        _ => return Err(Error::parse("expected a JSON array of objects")),
    };
    items
.into_iter()
.map(|item| match item {
            Value::Object(fields) => Ok(fields.into_iter().map(|(name, value)| (name, text_value(&value))).collect()),
            _ => Err(Error::parse("expected a JSON array of objects")),
        })
.collect()
}

/// ObjectIds from a Create answer: an array of numbers, strings or objects holding `ObjectId`.
pub fn object_ids(body: &[u8]) -> Result<Vec<String>, Error> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    let value: Value = serde_json::from_slice(body).map_err(|error| Error::parse(error.to_string()))?;
    let items = match value {
        Value::Array(items) => items,
        other => vec![other],
    };
    items
.into_iter()
.map(|item| match &item {
            Value::Object(fields) => fields.get("ObjectId").and_then(text_value).ok_or_else(|| Error::parse("a created object has no ObjectId")),
            other => text_value(other).ok_or_else(|| Error::parse("a created ObjectId is null")),
        })
.collect()
}

fn object_json(row: &ObjectRow) -> Value {
    Value::Object(row.iter().map(|(field, value)| (field.clone(), json_value(field, value.as_deref()))).collect::<Map<_, _>>())
}

impl<T: Transport> RestSession<T> {
    /// Signs in with the standard login resource. The password is sent once and not kept.
    pub fn login(mut transport: T, base: &str, database: &str, user: &str, password: &str) -> Result<Self, Error> {
        let base = check_base(base)?;
        if database.trim().is_empty() || user.trim().is_empty() {
            return Err(Error::refused("Enter the EPPM database name and user"));
        }
        let request = HttpRequest {
            method: Method::Post,
            url: format!("{base}/login?DatabaseName={}", encode(database.trim())),
            headers: vec![("username".into(), user.to_owned()), ("password".into(), password.to_owned())],
            body: None,
            durable: false,
        };
        let response = transport.send(&request)?;
        if !response.success() {
            return Err(status_error(&response));
        }
        let cookies = response.cookies();
        if cookies.is_empty() {
            return Err(Error::refused("EPPM accepted the sign-in but returned no session cookie. Use an OAuth token for this server."));
        }
        Ok(Self { transport, base, login_name: user.to_owned(), auth: Auth::Session(cookies.join("; ")) })
    }

    /// Uses an OAuth access token issued for `login_name` (cloud or OAuth-enabled servers).
    pub fn with_token(transport: T, base: &str, login_name: &str, token: &str) -> Result<Self, Error> {
        let base = check_base(base)?;
        if token.trim().is_empty() || token.contains(['\r', '\n']) {
            return Err(Error::refused("Paste the OAuth access token on one line"));
        }
        Ok(Self { transport, base, login_name: login_name.to_owned(), auth: Auth::Token(token.trim().to_owned()) })
    }

    pub fn logout(mut self) -> Result<(), Error> {
        if matches!(self.auth, Auth::Session(_)) {
            let request = self.request(Method::Post, format!("{}/logout", self.base), None, false);
            let _ = self.transport.send(&request)?;
        }
        Ok(())
    }

    fn request(&self, method: Method, url: String, body: Option<Vec<u8>>, durable: bool) -> HttpRequest {
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        match &self.auth {
            Auth::Session(cookie) => headers.push(("Cookie".into(), cookie.clone())),
            Auth::Token(token) => headers.push(("Authorization".into(), format!("Bearer {token}"))),
        }
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        HttpRequest { method, url, headers, body, durable }
    }

    /// Sends a read, retrying only a rate-limited or busy answer (never a write).
    fn send_read(&mut self, request: &HttpRequest) -> Result<HttpResponse, Error> {
        let mut attempt = 0;
        loop {
            let response = self.transport.send(request)?;
            match retry_after(&response) {
                Some(delay) if attempt < READ_RETRIES => {
                    attempt += 1;
                    // The browser cannot sleep: it tries again at once (the same final error after the same retries).
                    #[cfg(not(target_arch = "wasm32"))]
                    std::thread::sleep(delay);
                    #[cfg(target_arch = "wasm32")]
                    let _ = delay;
                }
                _ => return if response.success() { Ok(response) } else { Err(status_error(&response)) },
            }
        }
    }

    fn path(object: &str) -> Result<&'static str, Error> {
        rest_catalog::object_path(object).ok_or_else(|| Error::refused(format!("{object} is not an enterprise REST service")))
    }

    /// The read URL for a request (exposed for the CLI's dry listing and the tests).
    pub fn read_url(&self, request: &ReadRequest) -> Result<String, Error> {
        request.check()?;
        let mut url = format!("{}{}?Fields={}", self.base, Self::path(&request.object)?, encode(&request.fields.join(",")));
        if let Some(filter) = &request.filter {
            url.push_str(&format!("&Filter={}", encode(&filter.rest()?)));
        }
        if let Some(order) = &request.order_by {
            url.push_str(&format!("&OrderBy={}", encode(order)));
        }
        Ok(url)
    }

    /// The field list EPPM publishes for an object (`GET /<object>/fields`).
    pub fn fields(&mut self, object: &str) -> Result<Vec<u8>, Error> {
        let request = self.request(Method::Get, format!("{}{}/fields", self.base, Self::path(object)?), None, false);
        Ok(self.send_read(&request)?.body)
    }
}

impl<T: Transport> Remote for RestSession<T> {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Rest
    }

    fn login_name(&self) -> &str {
        &self.login_name
    }

    fn read(&mut self, request: &ReadRequest) -> Result<Vec<ObjectRow>, Error> {
        let url = self.read_url(request)?;
        let http = self.request(Method::Get, url, None, false);
        let response = self.send_read(&http)?;
        rows(&response.body)
    }

    fn write(&mut self, object: &str, operation: Operation, rows: &[ObjectRow]) -> Result<Vec<String>, Error> {
        if rows.is_empty() || rows.len() > MAX_OBJECTS_PER_CALL {
            return Err(Error::refused(format!("One EPPM call takes 1 to {MAX_OBJECTS_PER_CALL} objects")));
        }
        for row in rows {
            row.keys().try_for_each(|field| check_field(field))?;
        }
        let method = match operation {
            Operation::Create => Method::Post,
            Operation::Update => Method::Put,
            Operation::Delete => Method::Delete,
        };
        let body = Value::Array(rows.iter().map(object_json).collect());
        let bytes = serde_json::to_vec(&body).map_err(|error| Error::parse(error.to_string()))?;
        let request = self.request(method, format!("{}{}", self.base, Self::path(object)?), Some(bytes), true);
        let response = self.transport.send(&request)?;
        if !response.success() {
            return Err(status_error(&response));
        }
        match operation {
            Operation::Create => object_ids(&response.body),
            Operation::Update | Operation::Delete => Ok(Vec::new()),
        }
    }

    fn job(&mut self, plan: &JobPlan) -> Result<JobReceipt, Error> {
        let path = rest_catalog::action_path("Job", &plan.job).ok_or_else(|| Error::refused(format!("{} is not an enterprise REST job", plan.job)))?;
        let mut body = Map::new();
        let ids: Vec<Value> = plan.projects.iter().map(|id| json_value("ObjectId", Some(id))).collect();
        body.insert("ProjectObjectId".into(), Value::Array(ids));
        for (field, value) in &plan.parameters {
            check_field(field)?;
            body.insert(field.clone(), json_value(field, value.as_deref()));
        }
        let bytes = serde_json::to_vec(&Value::Object(body)).map_err(|error| Error::parse(error.to_string()))?;
        let request = self.request(Method::Post, format!("{}{path}", self.base), Some(bytes), true);
        let response = self.transport.send(&request)?;
        if !response.success() {
            return Err(status_error(&response));
        }
        let answer = rows(&response.body)?;
        let first = answer.first();
        Ok(JobReceipt {
            job_id: first.and_then(|row| row.get("JobId").cloned().flatten()),
            status: first.and_then(|row| row.get("JobStatus").cloned().flatten()),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::eppm::contract::{Filter, Literal, TransportError};
    use std::collections::VecDeque;

    /// A scripted transport: answers in order and records every request.
    #[derive(Default)]
    pub(crate) struct Script {
        pub(crate) answers: VecDeque<Result<HttpResponse, TransportError>>,
        pub(crate) sent: Vec<HttpRequest>,
    }

    impl Script {
        pub(crate) fn answer(mut self, status: u16, body: &str) -> Self {
            self.answers.push_back(Ok(HttpResponse { status, headers: Vec::new(), body: body.as_bytes().to_vec() }));
            self
        }
    }

    impl Transport for &mut Script {
        fn send(&mut self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
            self.sent.push(request.clone());
            self.answers.pop_front().unwrap_or_else(|| Err(TransportError::NotSent("no scripted answer".into())))
        }
    }

    #[test]
    fn login_keeps_the_session_cookie_and_not_the_password() {
        let mut script = Script::default();
        script.answers.push_back(Ok(HttpResponse { status: 200, headers: vec![("Set-Cookie".into(), "JSESSIONID=abc; Path=/refws; HttpOnly".into())], body: Vec::new() }));
        let session = RestSession::login(&mut script, "https://eppm.example/refws/restapi/", "PMDB", "ann", "pw").unwrap();
        assert!(matches!(&session.auth, Auth::Session(cookie) if cookie == "JSESSIONID=abc"));
        drop(session);
        assert_eq!(script.sent[0].url, "https://eppm.example/refws/restapi/login?DatabaseName=PMDB");
        assert!(RestSession::login(&mut Script::default(), "http://eppm.example/refws", "PMDB", "ann", "pw").is_err());
    }

    #[test]
    fn reads_encode_fields_filter_and_order_and_parse_rows() {
        let mut script = Script::default().answer(200, r#"[{"ObjectId": 7, "Name": "Pour", "Finish": null, "IsBaseline": false}]"#);
        let mut session = RestSession::with_token(&mut script, "https://eppm.example/refws/restapi", "ann", "tok").unwrap();
        let request = ReadRequest {
            object: "Activity".into(),
            fields: vec!["ObjectId".into(), "Name".into()],
            filter: Some(Filter::eq("ProjectObjectId", Literal::Integer(5))),
            order_by: Some("ObjectId".into()),
        };
        let rows = session.read(&request).unwrap();
        assert_eq!(rows[0]["ObjectId"].as_deref(), Some("7"));
        assert_eq!(rows[0]["Finish"], None);
        assert_eq!(rows[0]["IsBaseline"].as_deref(), Some("false"));
        drop(session);
        assert_eq!(script.sent[0].url, "https://eppm.example/refws/restapi/activity?Fields=ObjectId%2CName&Filter=ProjectObjectId%20%3Aeq%3A%205&OrderBy=ObjectId");
        assert!(script.sent[0].headers.iter().any(|(name, value)| name == "Authorization" && value == "Bearer tok"));
        assert!(!script.sent[0].durable);
    }

    #[test]
    fn writes_are_durable_json_arrays_and_creates_return_ids() {
        let mut script = Script::default().answer(201, "[41, 42]");
        let mut session = RestSession::with_token(&mut script, "https://eppm.example/refws/restapi", "ann", "tok").unwrap();
        let row: ObjectRow = [("Name".to_owned(), Some("A".to_owned())), ("ProjectObjectId".to_owned(), Some("5".to_owned()))].into();
        let ids = session.write("Activity", Operation::Create, &[row.clone(), row]).unwrap();
        assert_eq!(ids, ["41", "42"]);
        drop(session);
        let sent = &script.sent[0];
        assert!(sent.durable);
        assert_eq!(sent.method, Method::Post);
        let body: Value = serde_json::from_slice(sent.body.as_ref().unwrap()).unwrap();
        assert_eq!(body[0]["ProjectObjectId"], Value::from(5));
    }

    #[test]
    fn jobs_post_project_ids_to_the_catalogued_action() {
        let mut script = Script::default().answer(201, r#"{"JobId": "J1", "JobStatus": "Delegated"}"#);
        let mut session = RestSession::with_token(&mut script, "https://eppm.example/refws/restapi", "ann", "tok").unwrap();
        let plan = JobPlan { job: "Schedule".into(), projects: vec!["5".into()], parameters: ObjectRow::new() };
        let receipt = session.job(&plan).unwrap();
        assert_eq!(receipt.job_id.as_deref(), Some("J1"));
        drop(session);
        assert!(script.sent[0].url.ends_with("/job/schedule"));
        assert!(RestSession::with_token(&mut Script::default(), "https://e.example/refws/restapi", "ann", "tok").unwrap().job(&JobPlan { job: "DropDatabase".into(), projects: vec![], parameters: ObjectRow::new() }).is_err());
    }
}
