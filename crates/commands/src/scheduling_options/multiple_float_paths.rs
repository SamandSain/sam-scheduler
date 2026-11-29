//! Calculate multiple float paths (FP-1: the settings and the general-graph calculation; the
//! options dialog and exchange follow). A project made in Sam is not converted with this option
//! on (`admits`); a project already on the rules saves it once its path settings are chosen.
use super::{Admits, Entry, rows};
use sam_domain::schedule::ScheduleSettings;

pub(super) const ENTRY: Entry = Entry::new("multiple_float_paths", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT]).compat_refuses(refuses);

fn refuses(settings: &ScheduleSettings) -> bool {
    settings.multiple_float_paths && settings.float_paths.as_ref().is_none_or(|f| f.problem().is_some())
}
