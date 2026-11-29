//! Schedule automatically when a change affects dates (AUTO-1).
//!
//! The option changes when a Schedule runs, not how it calculates, so both values are admitted
//! on Sam's own rules and on a project that uses the rules. With it selected, a reviewed
//! activity-network edit that can move dates is followed by a Schedule in the same Preview
//! (`activity_network::stage`); the edit is never committed on its own. The standard behaviour does not write the
//! option to the XER (MOT0, MOT1), so the export still refuses a project that holds it.
use super::{Admits, Entry, rows};

pub(super) const ENTRY: Entry = Entry::new("automatic_scheduling", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT]);
