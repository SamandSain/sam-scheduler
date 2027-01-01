//! The operation registry for agents.
//!
//! One list of operations, read by the command line (`sam-scheduler call OP REQUEST.json|-`, `help --json`) and by
//! the MCP server (`sam-scheduler mcp`), so the two cannot drift apart. Each operation has a stable dotted name, a
//! JSON Schema of its request, its kind (read, preview or commit), the area it belongs to and the targets it serves
//! (a local workspace, the shared server, or both). Every change goes Preview then Commit through the reviewed
//! command layer: a Preview returns the exact change lines and a fingerprint; a Commit takes both back, and the core
//! stages the change again and refuses unless the revision, the fingerprint and every line still match.
//!
//! no administration; the unbound `workspace apply` is never exposed (agents edit through the reviewed
//! `project.edit`); the shared server is reached only with the person's saved, encrypted sign-in, and no password
mod context;
mod error;
mod ops;
mod registry;
mod review;
mod takes;
pub mod schema;
pub mod mcp;
pub use context::PreviewCache;
mod target;
mod unattended;

pub use context::{Context, Scope, TargetSpec};
pub use unattended::{allowed_without_asking, any_allowed_without_asking, commit_without_asking, registered_targets};
pub use error::{AgentError, Class, Code, plain_words};
pub use registry::{Area, Builder, Effect, Kind, Operation, Read, ReadRun, Registry, SCHEMA, admits, common_fields, envelope, registry};
pub use review::{Ask, Commit, Line, MAX_SHOWN_LINES, Reviewed, RunFn, StageFn, Staged};
pub use target::{Common, Opened, Project, Targets};

pub use context::Scratch;
pub use registry::{ScopedProjectRead, ScopedTargetRead};
pub use review::{ReviewedTarget, TargetAsk, TargetRunFn, TargetStageFn};
