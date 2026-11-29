//! Use assigned calendar conversion factors.
use super::{Admits, Entry, rows};

pub(super) const ENTRY: Entry = Entry::new("admin_use_assigned_calendar_conversions", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT]);
