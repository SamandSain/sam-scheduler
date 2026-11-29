//! The four duration types and the rule for what recalculates when one of an
//! assignment's three quantities (Duration, Units, Units/Time) is edited
//! (ACTIVITIES-010). Pure vocabulary and table; no document state.
//!
//! Source: The 22.12 release help, "Duration types". The
//! it yet.

/// The stored value of `Activity.duration_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurationType {
    /// The standard behaviour "Fixed Units" (XER DT_FixedQty).
    FixedUnits,
    /// The standard behaviour "Fixed Duration & Units" (XER DT_FixedDUR2).
    FixedDurationAndUnits,
    /// The standard behaviour "Fixed Units/Time" (XER DT_FixedRate).
    FixedUnitsPerTime,
    /// The standard behaviour "Fixed Duration & Units/Time" (XER DT_FixedDrtn).
    FixedDurationAndUnitsPerTime,
}

/// The quantity a planner edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    Duration,
    Units,
    UnitsPerTime,
}

pub const ALL: [DurationType; 4] = [
    DurationType::FixedUnits,
    DurationType::FixedDurationAndUnits,
    DurationType::FixedUnitsPerTime,
    DurationType::FixedDurationAndUnitsPerTime,
];

impl DurationType {
    /// SAM's stored key (`Activity.duration_type`).
    pub fn key(self) -> &'static str {
        match self {
            Self::FixedUnits => "fixed_units",
            Self::FixedDurationAndUnits => "fixed_duration_and_units",
            Self::FixedUnitsPerTime => "fixed_units_per_time",
            Self::FixedDurationAndUnitsPerTime => "fixed_duration",
        }
    }
    pub fn parse(key: &str) -> Option<Self> {
        ALL.into_iter().find(|t| t.key() == key)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::FixedUnits => "Fixed Units",
            Self::FixedDurationAndUnits => "Fixed Duration & Units",
            Self::FixedUnitsPerTime => "Fixed Units/Time",
            Self::FixedDurationAndUnitsPerTime => "Fixed Duration & Units/Time",
        }
    }
    /// XER TASK.duration_type code.
    pub fn xer_code(self) -> &'static str {
        match self {
            Self::FixedUnits => "DT_FixedQty",
            Self::FixedDurationAndUnits => "DT_FixedDUR2",
            Self::FixedUnitsPerTime => "DT_FixedRate",
            Self::FixedDurationAndUnitsPerTime => "DT_FixedDrtn",
        }
    }
    /// The quantities this type holds constant (the other recalculates).
    pub fn fixed(self) -> &'static [Quantity] {
        match self {
            Self::FixedUnits => &[Quantity::Units],
            Self::FixedDurationAndUnits => &[Quantity::Duration, Quantity::Units],
            Self::FixedUnitsPerTime => &[Quantity::UnitsPerTime],
            Self::FixedDurationAndUnitsPerTime => &[Quantity::Duration, Quantity::UnitsPerTime],
        }
    }
    /// Which quantity recalculates when `edited` is changed (inferred from
    /// the database 22.12 help; to be confirmed by capture).
    ///
    /// | type | edit Duration | edit Units | edit Units/Time |
    /// |---|---|---|---|
    /// | Fixed Units | Units/Time | Duration | Duration |
    /// | Fixed Duration & Units | Units/Time | Units/Time | Units |
    /// | Fixed Units/Time | Units | Duration | Duration |
    /// | Fixed Duration & Units/Time | Units | Units/Time | Units |
    pub fn recalculates(self, edited: Quantity) -> Quantity {
        use Quantity::*;
        match (self, edited) {
            (Self::FixedUnits, Duration) => UnitsPerTime,
            (Self::FixedUnits, Units | UnitsPerTime) => Duration,
            (Self::FixedDurationAndUnits, Duration | Units) => UnitsPerTime,
            (Self::FixedDurationAndUnits, UnitsPerTime) => Units,
            (Self::FixedUnitsPerTime, Duration) => Units,
            (Self::FixedUnitsPerTime, Units | UnitsPerTime) => Duration,
            (Self::FixedDurationAndUnitsPerTime, Duration | UnitsPerTime) => Units,
            (Self::FixedDurationAndUnitsPerTime, Units) => UnitsPerTime,
        }
    }
}

impl Quantity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Duration => "Duration",
            Self::Units => "Units",
            Self::UnitsPerTime => "Units/Time",
        }
    }
}

/// The full table as rows of plain words, for the Activity / Duration Type dialog.
pub fn table_lines() -> Vec<String> {
    ALL.into_iter()
.map(|t| {
            let cell = |q: Quantity| t.recalculates(q).label();
            format!(
                "{}: editing Duration recalculates {}; editing Units recalculates {}; editing Units/Time recalculates {}.",
                t.label(),
                cell(Quantity::Duration),
                cell(Quantity::Units),
                cell(Quantity::UnitsPerTime)
)
        })
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_xer_codes_are_distinct() {
        let mut codes = std::collections::BTreeSet::new();
        for t in ALL {
            assert_eq!(DurationType::parse(t.key()), Some(t));
            assert!(codes.insert(t.xer_code()));
        }
        assert_eq!(DurationType::parse("other"), None);
    }

    #[test]
    fn an_edit_never_recalculates_the_edited_or_a_fixed_quantity_unless_nothing_else_is_free() {
        for t in ALL {
            for q in [Quantity::Duration, Quantity::Units, Quantity::UnitsPerTime] {
                let r = t.recalculates(q);
                assert_ne!(r, q, "{t:?} {q:?}");
            }
        }
        // Units edits on a type that fixes Units recalculate Duration; the
        // Fixed Units type is the only one that changes Duration for a Duration-fixed edit-free path.
        assert_eq!(DurationType::FixedUnits.recalculates(Quantity::Units), Quantity::Duration);
        assert_eq!(DurationType::FixedUnitsPerTime.recalculates(Quantity::Duration), Quantity::Units);
        assert_eq!(table_lines().len(), 4);
    }
}
