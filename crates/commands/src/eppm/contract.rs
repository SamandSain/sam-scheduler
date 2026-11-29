//! The provider-neutral EPPM contract: one request and change model for the REST, SOAP and
//! database providers, and the HTTP transport boundary the LAN client implements.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// One business object as a provider returns it: field name to exact text (`None` is null).
pub type ObjectRow = BTreeMap<String, Option<String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Database,
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_uppercase().as_str() {
            "GET" => Some(Self::Get),
            "POST" => Some(Self::Post),
            "PUT" => Some(Self::Put),
            "DELETE" => Some(Self::Delete),
            _ => None,
        }
    }
}

/// A request a connector built. The transport sends it unchanged and never logs `headers`
/// values or the body (they may hold credentials or session cookies).
#[derive(Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// True when the request may change durable state on the server. A transport must report a
    /// lost response to such a request as `Indeterminate`, never as `NotSent`.
    pub durable: bool,
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
.field("method", &self.method)
.field("url", &self.url)
.field("headers", &self.headers.iter().map(|(name, _)| name).collect::<Vec<_>>())
.field("body_bytes", &self.body.as_ref().map(Vec::len))
.field("durable", &self.durable)
.finish()
    }
}

#[derive(Clone, Debug, Default)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers.iter().filter(move |(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    pub fn success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The `name=value` part of every Set-Cookie header, for a session cookie.
    pub fn cookies(&self) -> Vec<String> {
        self.header("set-cookie").filter_map(|value| value.split(';').next()).map(|pair| pair.trim().to_owned()).filter(|pair| pair.contains('=')).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "message")]
pub enum TransportError {
    /// Nothing reached the server: name resolution, connect or TLS failed before the request.
    NotSent(String),
    /// The request may have reached the server and no complete response came back.
    Indeterminate(String),
}

/// Sends one HTTP request. Implemented over HTTPS by `sam_lan_client::eppm::HttpsTransport` and
/// by scripted transports in the contract tests.
pub trait Transport {
    fn send(&mut self, request: &HttpRequest) -> Result<HttpResponse, TransportError>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Error {
    Transport { error: TransportError },
    /// The provider answered with an error status (REST) or HTTP failure.
    Status { status: u16, message: String },
    /// A SOAP Fault.
    Fault { code: String, message: String },
    /// SAM refused before sending anything: validation, a gate, a stale row or lost permission.
    Refused { message: String },
    /// The provider's answer could not be read.
    Parse { message: String },
}

impl Error {
    pub fn refused(message: impl Into<String>) -> Self {
        Self::Refused { message: message.into() }
    }

    pub fn parse(message: impl Into<String>) -> Self {
        Self::Parse { message: message.into() }
    }

    /// True when a durable request may have been applied.
    pub fn indeterminate(&self) -> bool {
        matches!(self, Self::Transport { error: TransportError::Indeterminate(_) })
    }
}

impl From<TransportError> for Error {
    fn from(error: TransportError) -> Self {
        Self::Transport { error }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport { error: TransportError::NotSent(message) } => write!(f, "Could not reach EPPM: {message}"),
            Self::Transport { error: TransportError::Indeterminate(message) } => {
                write!(f, "EPPM did not answer after the request was sent ({message}); the change may or may not have been applied. Read the objects back before trying again.")
            }
            Self::Status { status, message } => write!(f, "EPPM answered {status}: {message}"),
            Self::Fault { code, message } => write!(f, "EPPM Web Services fault {code}: {message}"),
            Self::Refused { message } => f.write_str(message),
            Self::Parse { message } => write!(f, "Could not read EPPM's answer: {message}"),
        }
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.to_string()
    }
}

/// A literal in a filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Literal {
    Integer(i64),
    Text(String),
}

/// A read filter. Rendered for REST (`Field:eq: value`) and SOAP (an SQL-style where clause)
/// from one tree, so a read means the same on both providers. Field names are checked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Filter {
    Eq { field: String, value: Literal },
    Gt { field: String, value: Literal },
    Gte { field: String, value: Literal },
    Lt { field: String, value: Literal },
    Lte { field: String, value: Literal },
    In { field: String, values: Vec<i64> },
    Like { field: String, pattern: String },
    IsNull { field: String },
    And { all: Vec<Filter> },
    Or { any: Vec<Filter> },
}

pub fn check_field(name: &str) -> Result<(), Error> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || c == '_') && name.len() <= 128;
    if ok { Ok(()) } else { Err(Error::refused(format!("{name:?} is not an EPPM field name"))) }
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn literal(value: &Literal) -> String {
    match value {
        Literal::Integer(n) => n.to_string(),
        Literal::Text(text) => quoted(text),
    }
}

impl Filter {
    pub fn eq(field: &str, value: Literal) -> Self {
        Self::Eq { field: field.to_owned(), value }
    }

    fn check(&self) -> Result<(), Error> {
        match self {
            Self::Eq { field, .. }
            | Self::Gt { field, .. }
            | Self::Gte { field, .. }
            | Self::Lt { field, .. }
            | Self::Lte { field, .. }
            | Self::Like { field, .. }
            | Self::IsNull { field } => check_field(field),
            Self::In { field, values } => {
                check_field(field)?;
                if values.is_empty() { Err(Error::refused("An IN filter needs at least one value")) } else { Ok(()) }
            }
            Self::And { all: parts } | Self::Or { any: parts } => {
                if parts.is_empty() {
                    return Err(Error::refused("An AND or OR filter needs at least one part"));
                }
                parts.iter().try_for_each(Self::check)
            }
        }
    }

    /// REST query syntax (EPPM REST API 26: `:eq:`, `:gt:`, `:lt:`, `:gte:`, `:lte:`,
    /// `:and:`, `:or:`, `IN(...)`, `:like:`). Unverified: parentheses around an OR group and the
    /// null test, which the endpoint pages do not show.
    pub fn rest(&self) -> Result<String, Error> {
        self.check()?;
        Ok(self.render_rest())
    }

    fn render_rest(&self) -> String {
        match self {
            Self::Eq { field, value } => format!("{field} :eq: {}", literal(value)),
            Self::Gt { field, value } => format!("{field} :gt: {}", literal(value)),
            Self::Gte { field, value } => format!("{field} :gte: {}", literal(value)),
            Self::Lt { field, value } => format!("{field} :lt: {}", literal(value)),
            Self::Lte { field, value } => format!("{field} :lte: {}", literal(value)),
            Self::In { field, values } => {
                format!("{field} IN({})", values.iter().map(i64::to_string).collect::<Vec<_>>().join(","))
            }
            Self::Like { field, pattern } => format!("{field} :like: {}", quoted(pattern)),
            Self::IsNull { field } => format!("{field} :eq: null"),
            Self::And { all } => all.iter().map(Self::render_rest).collect::<Vec<_>>().join(" :and: "),
            Self::Or { any } => format!("({})", any.iter().map(Self::render_rest).collect::<Vec<_>>().join(" :or: ")),
        }
    }


}

/// A read of one business object type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRequest {
    /// Business object name as the services name it, such as `Activity` or `Timesheet`.
    pub object: String,
    pub fields: Vec<String>,
    #[serde(default)]
    pub filter: Option<Filter>,
    #[serde(default)]
    pub order_by: Option<String>,
}

impl ReadRequest {
    pub fn check(&self) -> Result<(), Error> {
        check_field(&self.object)?;
        if self.fields.is_empty() {
            return Err(Error::refused("Name at least one field to read"));
        }
        self.fields.iter().try_for_each(|field| check_field(field))?;
        if let Some(order) = &self.order_by {
            let mut words = order.split_whitespace();
            check_field(words.next().unwrap_or_default())?;
            if !matches!(words.next(), None | Some("asc" | "desc" | "ASC" | "DESC")) || words.next().is_some() {
                return Err(Error::refused("OrderBy takes a field and an optional asc or desc"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Create,
    Update,
    Delete,
}

/// One object of a reviewed plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Update and delete: the object's ObjectId. Create: none.
    #[serde(default)]
    pub object_id: Option<String>,
    /// Update and delete of an object with a multi-part key (Timesheet: TimesheetPeriodObjectId
    /// and ResourceObjectId): its key fields. Empty for ObjectId objects.
    #[serde(default)]
    pub key: ObjectRow,
    /// Create and update: the fields to set. Delete: none.
    #[serde(default)]
    pub values: ObjectRow,
    /// Update and delete: the fields as the user read them (at least those changed, plus the
    /// revision field `LastUpdateDate` where the object has one).
    #[serde(default)]
    pub base: Option<ObjectRow>,
}

/// A reviewed plan: changes to one business object type, sent as one provider request, which is
/// the only atomic boundary SAM relies on (unverified: that EPPM applies a multi-object request
/// all or nothing; a partial result is detected by the readback and reported).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub object: String,
    pub operation: Operation,
    pub changes: Vec<Change>,
}

/// A job submission (schedule, level, apply actuals, summarize and the rest of the Job service).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobPlan {
    /// The Job operation as the Web Services name it, such as `Schedule` or `Level`.
    pub job: String,
    /// Projects the job changes (ObjectIds). Each is re-read at Commit.
    pub projects: Vec<String>,
    /// Further parameters, such as `NewDataDate`, passed as the service names them.
    #[serde(default)]
    pub parameters: ObjectRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobReceipt {
    pub job_id: Option<String>,
    pub status: Option<String>,
}

/// What a remote EPPM provider (REST or SOAP) does for the reviewed routes.
pub trait Remote {
    fn kind(&self) -> ProviderKind;
    /// The login name of the signed-in session.
    fn login_name(&self) -> &str;
    fn read(&mut self, request: &ReadRequest) -> Result<Vec<ObjectRow>, Error>;
    /// Sends the whole plan as one request. Create returns the new ObjectIds in order.
    fn write(&mut self, object: &str, operation: Operation, rows: &[ObjectRow]) -> Result<Vec<String>, Error>;
    fn job(&mut self, plan: &JobPlan) -> Result<JobReceipt, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_filter_renders_for_rest_and_soap() {
        let filter = Filter::And {
            all: vec![
                Filter::eq("ProjectObjectId", Literal::Integer(123)),
                Filter::Or { any: vec![Filter::Like { field: "Id".into(), pattern: "A'1%".into() }, Filter::IsNull { field: "WBSObjectId".into() }] },
                Filter::In { field: "ObjectId".into(), values: vec![1, 2] },
            ],
        };
        assert_eq!(filter.rest().unwrap(), "ProjectObjectId :eq: 123 :and: (Id :like: 'A''1%' :or: WBSObjectId :eq: null) :and: ObjectId IN(1,2)");
        assert!(Filter::eq("Name; DROP", Literal::Integer(1)).rest().is_err());
    }

    #[test]
    fn requests_never_debug_print_secrets() {
        let request = HttpRequest {
            method: Method::Post,
            url: "https://eppm.example/refws/restapi/login".into(),
            headers: vec![("password".into(), "secret".into())],
            body: Some(b"secret".to_vec()),
            durable: false,
        };
        assert!(!format!("{request:?}").contains("secret"));
    }

    #[test]
    fn read_requests_check_names_and_order() {
        let mut read = ReadRequest { object: "Activity".into(), fields: vec!["ObjectId".into()], filter: None, order_by: Some("ObjectId desc".into()) };
        assert!(read.check().is_ok());
        read.order_by = Some("ObjectId; drop".into());
        assert!(read.check().is_err());
    }
}
