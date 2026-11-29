//! Ignore relationships to and from other projects.
//!
//! CLOSED_PEERS qualifies its values on a retained project with a closed zero-lag Finish-to-Start
//! peer, which a converted project cannot have (both values behave alike there).
use super::{Admits, Entry};

const CLOSED_PEERS: &str = "SCHEDULE-002-STANDALONE-CLOSED";

pub(super) const ENTRY: Entry = Entry::new("ignore_external_relationships", Admits::Bools(&[false, true]), &[CLOSED_PEERS]);
