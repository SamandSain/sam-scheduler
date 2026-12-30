//! Read-only usage spreadsheet report; reuses the shared local-document guards of Remaining Usage.
pub mod role_limits;
use sam_domain::{usage_grid::{Request, UsageGrid}, workspace::ProjectDocument};
pub fn report(doc: &ProjectDocument, request: &Request) -> Result<UsageGrid, String> {
    // An imported project shows its file's resources and assignments (resource_copy::file_view).
    crate::resource_copy::calculate(doc, |doc| report_on(doc, request))
}
fn report_on(doc: &ProjectDocument, request: &Request) -> Result<UsageGrid, String> {
    crate::validate(doc)?;
    crate::require_capacity_edit(doc)?;
    if !sam_domain::resource_distribution::present(&doc.input) {
        crate::require_local_assignment_calculation(doc)?;
    }
    sam_engine::usage_grid(doc, request)
}

/// The usage spreadsheet for Material assignments (SUMM-3): the same guards and buckets, material units.
pub fn material_report(doc: &ProjectDocument, request: &Request) -> Result<UsageGrid, String> {
    // An imported project shows its file's resources and assignments (resource_copy::file_view).
    let shown = crate::resource_copy::view_document(doc);
    let doc = shown.as_ref();
    crate::validate(doc)?;
    crate::require_capacity_edit(doc)?;
    if !sam_domain::resource_distribution::present(&doc.input) {
        crate::require_local_assignment_calculation(doc)?;
    }
    sam_engine::material_usage_grid(doc, request)
}

/// A nonnegative exact fraction, as the usage spreadsheet writes hours ("3" or "7/3").
#[derive(Clone, Copy)]
struct Frac(u128, u128);
fn gcd(a: u128, b: u128) -> u128 { if b == 0 { a } else { gcd(b, a % b) } }
impl Frac {
    fn new(n: u128, d: u128) -> Result<Self, String> {
        if d == 0 { return Err("A usage value has a zero denominator".into()); }
        let g = gcd(n, d).max(1);
        Ok(Self(n / g, d / g))
    }
    fn parse(text: &str) -> Result<Self, String> {
        let (n, d) = text.split_once('/').unwrap_or((text, "1"));
        let num = |t: &str| t.parse::<u128>().map_err(|_| format!("Unreadable usage value {text:?}"));
        Self::new(num(n)?, num(d)?)
    }
    fn add(self, other: Self) -> Result<Self, String> {
        let overflow = || "A period sum is too large to keep exactly".to_string();
        let n = self.0.checked_mul(other.1).and_then(|a| other.0.checked_mul(self.1).and_then(|b| a.checked_add(b))).ok_or_else(overflow)?;
        Self::new(n, self.1.checked_mul(other.1).ok_or_else(overflow)?)
    }
    fn text(self) -> String { if self.1 == 1 { self.0.to_string() } else { format!("{}/{}", self.0, self.1) } }
}

/// The label of the bucket that holds days no financial period covers.
pub const OUTSIDE_PERIODS: &str = "Outside the financial periods";

/// The usage spreadsheet with one column per financial period of a calendar (FIN-PERIOD-3, INTERFACE-012 with
/// the period timescale). `calendar` names the calendar; None is allowed only when the project has exactly one.
/// Hours are the daily grid summed exactly into the period whose inclusive dates hold each day; days no period
/// covers go to a last bucket, so every row's buckets add to its total. The window (`from`, `to`) and
/// `cumulative` of the request apply; its timescale is ignored. This is the whole project: the user's displayed
/// period range is a screen setting and never changes the figures.
pub fn by_financial_period(doc: &ProjectDocument, calendar: Option<&str>, request: &Request) -> Result<UsageGrid, String> {
    let shown = crate::resource_copy::view_document(doc);
    let doc = shown.as_ref();
    use sam_domain::{finance::{self, Record}, usage_grid::{Bucket, Timescale}};
    let records = finance::read(doc)?;
    let calendars: Vec<&str> = records.iter().filter_map(|r| if let Record::Calendar { id, .. } = r { Some(id.as_str()) } else { None }).collect();
    let id = match calendar {
        Some(id) if calendars.contains(&id) => id,
        Some(id) => return Err(format!("Financial calendar {id:?} is not in this project; its calendars are {calendars:?}")),
        None => match calendars.as_slice() {
            [only] => *only,
            [] => return Err("This project has no financial calendar; add one with a financial period first".into()),
            many => return Err(format!("This project has several financial calendars {many:?}; choose one")),
        },
    };
    let mut periods: Vec<(&str, &str, &str, &str)> = records.iter().filter_map(|r| match r {
        Record::Period { id: pid, calendar_id, name, start, end } if calendar_id.as_str() == id => Some((pid.as_str(), name.as_str(), start.as_str(), end.as_str())),
        _ => None,
    }).collect();
    if periods.is_empty() {
        return Err(format!("Financial calendar {id:?} has no periods"));
    }
    periods.sort_by(|a, b| (a.2, a.0).cmp(&(b.2, b.0)));
    let day = report(doc, &Request { timescale: Timescale::Day, from: request.from.clone(), to: request.to.clone(), cumulative: false })?;
    let mut buckets: Vec<Bucket> = Vec::with_capacity(periods.len() + 1);
    for (_, name, start, end) in &periods {
        let next = chrono::NaiveDate::parse_from_str(end, "%Y-%m-%d").map_err(|e| e.to_string())?
.succ_opt().ok_or("A financial period ends at the last supported date")?;
        buckets.push(Bucket { start: (*start).into(), finish: next.format("%Y-%m-%d").to_string(), label: (*name).into() });
    }
    let outside = periods.len();
    let target: Vec<usize> = day.buckets.iter().map(|b| periods.iter().position(|p| p.2 <= b.start.as_str() && b.start.as_str() <= p.3).unwrap_or(outside)).collect();
    let n = if target.contains(&outside) {
        buckets.push(Bucket { start: String::new(), finish: String::new(), label: OUTSIDE_PERIODS.into() });
        outside + 1
    } else {
        outside
    };
    let spread = |values: &[String]| -> Result<Vec<String>, String> {
        if values.len() != target.len() {
            return Err("The usage spreadsheet returned a row that does not match its buckets".into());
        }
        let mut sums = vec![Frac(0, 1); n];
        for (i, text) in values.iter().enumerate() {
            sums[target[i]] = sums[target[i]].add(Frac::parse(text)?)?;
        }
        let mut run = Frac(0, 1);
        sums.into_iter().map(|s| if request.cumulative { run = run.add(s)?; Ok(run.text()) } else { Ok(s.text()) }).collect()
    };
    let rows = day.rows.iter().map(|r| Ok(sam_domain::usage_grid::Row {
        planned_units_hours: spread(&r.planned_units_hours)?,
        remaining_units_hours: spread(&r.remaining_units_hours)?,
..r.clone()
    })).collect::<Result<Vec<_>, String>>()?;
    Ok(UsageGrid {
        scope: format!("{} Columns are the periods of financial calendar {id} (daily hours summed exactly into the period holding each day; days no period covers are in a last column).", day.scope),
        cumulative: request.cumulative,
        buckets,
        rows,
..day
    })
}
