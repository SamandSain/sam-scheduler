//! version so we can confidently switch sam scheduler anywhere without needing to match a version").
//!
//! One source of truth for "which release is this, and what does that release do differently". A release comes from
//! an XER file's ERMHDR stamp, from an XML file's version, or from a company database's schema (the storage crate's
//! release markers); the answer is a `Profile`: the file layout of that release writes, the calculation rules that
//! release applies and how far SAM has proof for them. Nothing else in SAM decides on a version by itself.
//!
//! What is proven, and against what:
//! - 22.12 and 25.12: file layout and calculation rules, from the 270 receipt inputs run on both
//! - 5.0 to 15.2 (and "25.12 or later"): the XER file layouts the 25.12 release writes for them.
//! - Every other release is unproven: SAM applies the nearest proven release at or below it (the newest proven one for a
//!   newer release), says so in `Proof` lists what would prove it.

use serde::Serialize;

/// A release: the two numbers of "22.12", "25.12", "15.2" or "8.1". Longer stamps ("22.12.0",
/// "25.12.0.54843") are read by their first two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Release {
    pub major: u16,
    pub minor: u16,
}

impl Release {
    pub const fn new(major: u16, minor: u16) -> Self {
        Self { major, minor }
    }

    /// The release a version stamp names, or `None` when it is not a version number.
    pub fn parse(stamp: &str) -> Option<Self> {
        let mut parts = stamp.trim().split('.');
        let major = parts.next()?.parse::<u16>().ok()?;
        let minor = parts.next()?.parse::<u16>().ok()?;
        Some(Self { major, minor })
    }

    pub fn label(self) -> String {
        format!("{}.{}", self.major, self.minor)
    }
}

/// The 22.12 release, the first release SAM was proven against.
pub const P22_12: Release = Release::new(22, 12);
/// The 25.12 release, the newest release SAM has run against.
pub const P25_12: Release = Release::new(25, 12);
/// The newest release the standard export version list reaches with its own layout ("25.12 or later").
pub const NEWEST_PROVEN: Release = P25_12;
/// 15.2 and older: the releases the 25.12 release's XER export version list writes with dated role limits (ROLELIMIT).
pub const LAST_ROLE_LIMIT_RELEASE: Release = Release::new(15, 2);

/// The proven rule set a profile applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    P22_12,
    P25_12,
}

impl Basis {
    pub fn release(self) -> Release {
        match self {
            Basis::P22_12 => P22_12,
            Basis::P25_12 => P25_12,
        }
    }
}

/// How far SAM's proof for a release goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    /// The release itself was run (22.12, 25.12).
    Run,
    /// The release's XER file layout was captured from the 25.12 release's own export list; the release's own calculations were not run.
    FileLayoutOnly,
    /// Not run and not captured: the nearest proven release's rules are applied.
    Unproven,
}

/// What a release does when the standard behaviour calculates and writes a milestone's estimated weight (TASK.est_wt).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MilestoneEstWt {
    /// The input's value is kept (the 22.12 release wrote 1 where the input said 1: 806 of 806 milestones).
    KeepInput,
    /// The standard behaviour writes 0 on every start and finish milestone.
    Zero,
}

/// The per-release calculation rules: one field per difference found between releases. Add a field here for the next
/// difference; the consumers read it through the profile and never compare version numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CalcRules {
    pub milestone_est_wt: MilestoneEstWt,
    /// A not-started activity's 8-place assignment Units/Time is rewritten at 15 digits in a calculated export, unless
    /// the project resets Original Duration and Units to Remaining (PROJECT reset_planned_flag Y). The 25.12 release rewrote
    /// them in pub-xernative-wk2 (8.2 file), terminal-building-airport (5.0) and pub-xer-parser-test (23.12), whose
    /// flag is N, and kept them in pub-xer-splitter-rehab-2 (6.0) and pub-xer-checker-expressway (7.0), whose flag is Y
    ///; the 22.12 release rewrote them too in the same three files (cap22 captures: terminal 18 + 18,
    /// wk2 101 + 101, parser-test 31 + 31 rows; nightcov eight22.py), and the 25.12 release in a reference case (17.12, 183 + 183); the 19.12 release's
    /// own exports keep them with the flag N. A rule of the calculating
    /// release, read through the source profile: 22.12 and later rewrite, older releases keep.
    pub rewrites_eight_places: bool,
}

/// The XER table layout of a release's own export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum XerLayout {
    /// The 22.12 release: PROJECT without base_proj_id, base_proj_id1 and base_proj_id2.
    P22_12,
    /// The 25.12 release ("25.12 or later" in the standard export list).
    P25_12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct NewDatabaseSeed {
    /// Name of the US dollar currency row: "Dollar" in a new 22.12 database and in a new 25.12 one (the clean 22.12 databases of
    /// the cap22 captures write the same 17-row CURRTYPE table as 25.12's; the receipts' "US Dollar" came from their
    pub usd_currency_name: &'static str,
    /// PROJECT.name_sep_char of a project whose file has no such column: the new database's default ("," in 22.12's,
    pub name_sep_char: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    /// The release asked about; `None` when SAM runs standalone (nothing names a release).
    pub release: Option<Release>,
    pub basis: Basis,
    pub proof: Proof,
    pub layout: XerLayout,
    pub rules: CalcRules,
    pub seed: NewDatabaseSeed,
}

impl Profile {
    /// The profile for a release (`None`: SAM on its own, the newest the standard rules).
    pub fn for_release(release: Option<Release>) -> Self {
        let (basis, proof) = match release {
            None => (Basis::P25_12, Proof::Run),
            Some(r) if r == P25_12 => (Basis::P25_12, Proof::Run),
            Some(r) if r == P22_12 => (Basis::P22_12, Proof::Run),
            // The older file versions the 25.12 release writes (5.0 to 15.2): its layout, its rules.
            Some(r) if r <= LAST_ROLE_LIMIT_RELEASE => (Basis::P25_12, Proof::FileLayoutOnly),
            // Between 22.1 and 25.10 (22.12 is the nearest proven release at or below).
            Some(r) if r < P25_12 => (Basis::P22_12, Proof::Unproven),
            // Newer than 25.12: the newest proven release.
            Some(_) => (Basis::P25_12, Proof::Unproven),
        };
        let rules = match basis {
            Basis::P22_12 => CalcRules {
                milestone_est_wt: MilestoneEstWt::KeepInput,
                rewrites_eight_places: release.is_some_and(|r| r >= P22_12),
            },
            Basis::P25_12 => CalcRules { milestone_est_wt: MilestoneEstWt::Zero, rewrites_eight_places: true },
        };
        let layout = match basis {
            Basis::P22_12 => XerLayout::P22_12,
            Basis::P25_12 => XerLayout::P25_12,
        };
        let seed = match basis {
            Basis::P22_12 => NewDatabaseSeed { usd_currency_name: "Dollar", name_sep_char: "," },
            Basis::P25_12 => NewDatabaseSeed { usd_currency_name: "Dollar", name_sep_char: "." },
        };
        Self { release, basis, proof, layout, rules, seed }
    }

    /// The profile for an XER ERMHDR stamp or any version text; an unreadable stamp is standalone (newest).
    pub fn for_stamp(stamp: &str) -> Self {
        Self::for_release(Release::parse(stamp))
    }

    /// The profile SAM calculates and writes with for a file whose version stamp is `stamp`: `SAM_COMPAT_RELEASE` when it is set
    /// (a run that must behave as one release whatever the file's stamp says, such as checking SAM against the 25.12 release's
    /// captures of files that were written with a 22.12 stamp), else the stamp's release.
    pub fn for_source_stamp(stamp: &str) -> Self {
        release_override().map_or_else(|| Self::for_stamp(stamp), |release| Self::for_release(Some(release)))
    }

    /// The profile a project calculates and writes with: `SAM_COMPAT_RELEASE` / `set_release_override` when set, else the
    /// release the project came from (`ScheduleSettings::compat_release`, read from its file or database), else the newest
    /// The standard.
    pub fn for_project(project_release: Option<Release>) -> Self {
        Self::for_release(release_override().or(project_release))
    }

    /// The profile of a project with no source file or database: `SAM_COMPAT_RELEASE` when set, else the newest the standard.
    pub fn standalone() -> Self {
        Self::for_release(release_override())
    }

    /// A sentence for a report or a status line.
    pub fn describe(&self) -> String {
        let named = self.release.map_or_else(|| "no source release named".to_owned(), |r| format!("Release {}", r.label()));
        let basis = self.basis.release().label();
        match self.proof {
            Proof::Run => format!("{named}: calculation and file rules of release {basis} (compared against real runs)."),
            Proof::FileLayoutOnly => format!("{named}: XER layout as written by the source release; calculation rules of release {basis} (the release's own calculations were not run)."),
            Proof::Unproven => format!("{named}: unproven here; the rules of release {basis} are applied."),
        }
    }
}

/// The environment variable that makes a run behave as one release whatever its files and databases say.
pub const RELEASE_ENV: &str = "SAM_RULES_RELEASE";

/// A release set from code (a test or a setting) for this process; it wins over `SAM_COMPAT_RELEASE`.
static OVERRIDE: std::sync::Mutex<Option<Release>> = std::sync::Mutex::new(None);

/// Makes this process behave as `release` whatever its files and databases say; `None` clears it.
pub fn set_release_override(release: Option<Release>) {
    *OVERRIDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = release;
}

/// The release the process was told to behave as: `set_release_override`, else the one `SAM_COMPAT_RELEASE` names.
pub fn release_override() -> Option<Release> {
    let set = *OVERRIDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    set.or_else(|| crate::legacy_names::env_var(RELEASE_ENV).and_then(|text| Release::parse(&text)))
}

/// Every release SAM knows, newest last, with its proof; the docs table is checked against it.
pub const KNOWN_RELEASES: &[(&str, Proof)] = &[
    ("5.0", Proof::FileLayoutOnly), ("6.0", Proof::FileLayoutOnly), ("6.1", Proof::FileLayoutOnly),
    ("6.2", Proof::FileLayoutOnly), ("7.0", Proof::FileLayoutOnly), ("8.0", Proof::FileLayoutOnly),
    ("8.1", Proof::FileLayoutOnly), ("8.2", Proof::FileLayoutOnly), ("15.1", Proof::FileLayoutOnly),
    ("15.2", Proof::FileLayoutOnly),
    ("22.1", Proof::Unproven), ("22.2", Proof::Unproven), ("22.3", Proof::Unproven), ("22.4", Proof::Unproven),
    ("22.5", Proof::Unproven), ("22.6", Proof::Unproven), ("22.7", Proof::Unproven), ("22.8", Proof::Unproven),
    ("22.9", Proof::Unproven), ("22.10", Proof::Unproven), ("22.11", Proof::Unproven), ("22.12", Proof::Run),
    ("23.1", Proof::Unproven), ("23.4", Proof::Unproven), ("23.10", Proof::Unproven), ("23.12", Proof::Unproven),
    ("24.1", Proof::Unproven), ("24.4", Proof::Unproven), ("24.10", Proof::Unproven), ("24.12", Proof::Unproven),
    ("25.1", Proof::Unproven), ("25.4", Proof::Unproven), ("25.12", Proof::Run),
    ("26.1", Proof::Unproven), ("26.4", Proof::Unproven),
];

/// A double as the standard behaviour prints it in an XER (a computed Units/Time, a quantity): 15 significant digits, trailing
/// zeros removed (40/49 is 0.816326530612245, 2/27 is 0.0740740740740741, 241/24 is 10.0416666666667). Shared by the
/// XER writer (`sam_exchange::compat_number`) and the engine's Units/Time edits.
pub fn compat_number(x: f64) -> String {
    if !x.is_finite() || x == 0.0 {
        return "0".into();
    }
    // The standard digits: the double scaled by a power of ten to an 18-digit whole number in double arithmetic (one rounding of the
    // product), then rounded half up to 15 digits.
    // minute-exact hours) it matches the 25.12 release on 1,595 of 1,596 and the 22.12 release on 376 of 376, where rounding the exact binary
    // value matched 1,154 and the shortest form rounded half-even 1,337; over every Task Dependent rate with more than 9
    // places in the 3,970 standard-written h2-batch exports it matches 53,433 of 53,439 near rows, the shortest form half-even
    // 53,120 (it fixes 314 and loses 1: spd-cca16146-c3 T16P109201C0, 3551 / 344, whose quotient the standard behaviour holds lower).
    let Some((digits, exponent)) = compat_digits(x.abs()) else { return format!("{x}") };
    let digits = digits.to_string();
    let point = exponent + 1;
    let plain = if point <= 0 {
        format!("0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
    } else if point as usize >= digits.len() {
        format!("{digits}{}", "0".repeat(point as usize - digits.len()))
    } else {
        format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
    };
    let plain = if plain.contains('.') { plain.trim_end_matches('0').trim_end_matches('.').to_owned() } else { plain };
    if x < 0.0 { format!("-{plain}") } else { plain }
}

/// The 15 significant digits the standard behaviour prints for a positive finite double, as a whole number of exactly 15 digits, and the
/// decimal exponent of its first digit (`compat_number`). None outside the range the scaling covers.
fn compat_digits(a: f64) -> Option<(u64, i64)> {
    const POW10: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20,
        1e21, 1e22,
    ];
    if !(a.is_finite() && a > 1e-250 && a < 1e250) {
        return None;
    }
    // a times 10^k, each factor an exact power of ten (10^22 at most), one rounding per factor.
    let scaled = |k: i64| -> f64 {
        if k < 0 {
            let mut v = a;
            let mut k = -k;
            while k > 22 { v /= POW10[22]; k -= 22; }
            v / POW10[k as usize]
        } else {
            let mut v = a;
            let mut k = k;
            while k > 22 { v *= POW10[22]; k -= 22; }
            v * POW10[k as usize]
        }
    };
    let mut e = a.log10().floor() as i64;
    let mut v = scaled(17 - e);
    if v >= 1e18 {
        e += 1;
        v = scaled(17 - e);
    } else if v < 1e17 {
        e -= 1;
        v = scaled(17 - e);
    }
    let n = v.round() as u128;
    let len = n.to_string().len() as i64;
    let first = e + len - 18;
    let drop = (len - 15).max(0) as u32;
    let p = 10u128.pow(drop);
    let mut kept = n / p;
    if drop > 0 && (n % p) * 2 >= p {
        kept += 1;
    }
    let mut first = first;
    if kept >= 10u128.pow(15) {
        kept /= 10;
        first += 1;
    }
    let kept = kept * 10u128.pow(15u32.saturating_sub(kept.to_string().len() as u32));
    Some((u64::try_from(kept).ok()?, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_read_by_their_first_two_numbers() {
        assert_eq!(Release::parse("25.12.0.54843"), Some(P25_12));
        assert_eq!(Release::parse("22.12.0"), Some(P22_12));
        assert_eq!(Release::parse("8.1"), Some(Release::new(8, 1)));
        assert_eq!(Release::parse("x"), None);
        assert_eq!(Release::parse("25"), None);
        assert!(Release::parse("23.4") < Release::parse("23.10"));
    }

    #[test]
    fn the_two_run_releases_differ_in_milestone_weight_and_layout() {
        let a = Profile::for_stamp("22.12");
        let b = Profile::for_stamp("25.12");
        assert_eq!((a.proof, b.proof), (Proof::Run, Proof::Run));
        assert_eq!(a.rules.milestone_est_wt, MilestoneEstWt::KeepInput);
        assert_eq!(b.rules.milestone_est_wt, MilestoneEstWt::Zero);
        assert_eq!((a.layout, b.layout), (XerLayout::P22_12, XerLayout::P25_12));
        assert_eq!((a.seed.usd_currency_name, b.seed.usd_currency_name), ("Dollar", "Dollar"));
        assert_eq!((a.seed.name_sep_char, b.seed.name_sep_char), (",", "."));
        // Not-started 8-place Units/Time: The 22.12 release and 25.12 rewrite them (unless the project resets planned to remaining),
        // and so do the releases between them; the 19.12 release and older keep them.
        assert!(a.rules.rewrites_eight_places && b.rules.rewrites_eight_places);
        assert!(Profile::for_stamp("8.2").rules.rewrites_eight_places && Profile::for_stamp("6.0").rules.rewrites_eight_places);
        assert!(Profile::for_stamp("23.12").rules.rewrites_eight_places);
        assert!(!Profile::for_stamp("19.12").rules.rewrites_eight_places && !Profile::for_stamp("17.12").rules.rewrites_eight_places);
    }

    #[test]
    fn standalone_is_the_newest_and_other_releases_follow_the_nearest_proven_one() {
        assert_eq!(Profile::for_release(None).basis, Basis::P25_12);
        assert_eq!(Profile::for_stamp("garbage").basis, Basis::P25_12);
        for (stamp, basis, proof) in [
            ("24.12", Basis::P22_12, Proof::Unproven),
            ("23.4", Basis::P22_12, Proof::Unproven),
            ("22.1", Basis::P22_12, Proof::Unproven),
            ("26.4", Basis::P25_12, Proof::Unproven),
            ("15.2", Basis::P25_12, Proof::FileLayoutOnly),
            ("5.0", Basis::P25_12, Proof::FileLayoutOnly),
        ] {
            let p = Profile::for_stamp(stamp);
            assert_eq!((p.basis, p.proof), (basis, proof), "{stamp}");
        }
    }

    #[test]
    fn the_known_release_table_agrees_with_the_profile() {
        for (label, proof) in KNOWN_RELEASES {
            assert_eq!(Profile::for_stamp(label).proof, *proof, "{label}");
        }
    }
}
