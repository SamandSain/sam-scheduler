//! Total Float threshold, in whole hours (planned owner: THRESHOLDS).
use super::{Admits, Entry, rows};

pub(super) const ENTRY: Entry = Entry::new("critical_threshold_hours", Admits::HoursFromZero, &[rows::CRITICALITY]);
