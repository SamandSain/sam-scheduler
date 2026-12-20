//! EPPM connectors and workflows.
//!
//! `contract` is the provider-neutral request and change model; `objects` maps the business
//! objects SAM reads on every provider; `review` is the reviewed Preview → Commit route for REST
//! and SOAP; `rest` and `rest_catalog` are the REST client and its 777-endpoint operation
//! matrix; `soap` is the Web Services client and its 124-service registry; `alias` holds the
//! named connections; `pmdb` reads the EPPM database through the D1 providers; `views` reads and changes the D7 dashboards, workspaces and views; `web_fields` projects the DD-08 field values; `status_review` reviews Team Member status updates (P4, UI-08); `workflows` lists the P4 workflows and reviews EPPM timesheet decisions and delegates. Nothing here was tested against a real EPPM server: every rule not settled

pub mod alias;
pub mod contract;
pub mod objects;
#[cfg(feature = "local-store")]
pub mod pmdb;
pub mod review;
pub mod rest;
pub mod rest_catalog;
#[cfg(feature = "local-store")]
pub mod status_review;
#[cfg(feature = "local-store")]
pub mod views;
#[cfg(feature = "local-store")]
pub mod web_fields;
#[cfg(feature = "local-store")]
pub mod workflows;

pub use contract::{Change, Error, Filter, HttpRequest, HttpResponse, JobPlan, JobReceipt, Literal, Method, ObjectRow, Operation, Plan, ProviderKind, ReadRequest, Remote, Transport, TransportError};
