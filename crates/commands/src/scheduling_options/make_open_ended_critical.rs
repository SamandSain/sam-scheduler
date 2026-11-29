//! Make open-ended activities critical (planned owner: THRESHOLDS).
use super::{Admits, Entry, rows};

pub(super) const ENTRY: Entry = Entry::new("make_open_ended_critical", Admits::Bools(&[false, true]), &[rows::CRITICALITY]);
