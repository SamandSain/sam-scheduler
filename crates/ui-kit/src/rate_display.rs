//! Decimal-first presentation of exact nonnegative rational strings. Never use f64.
pub fn exact(text: &str) -> String {
    let Some((a, b)) = text.split_once('/') else {
        return text.into();
    };
    let (Ok(n), Ok(d)) = (a.parse::<u128>(), b.parse::<u128>()) else {
        return text.into();
    };
    if d == 0 {
        return text.into();
    }
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    let mut factors = d / x;
    for prime in [2, 5] {
        while factors % prime == 0 {
            factors /= prime;
        }
    }
    let terminating = factors == 1;
    let mut result = (n / d).to_string();
    let mut remainder = n % d;
    if remainder == 0 {
        return result;
    }
    result.push('.');
    let mut places = 0;
    while remainder != 0 && (terminating || places < 4) {
        // Divide remainder * 10 without overflowing even for a u128 denominator.
        let (mut next, mut digit) = (0, 0u8);
        for _ in 0..10 {
            if next >= d - remainder {
                next -= d - remainder;
                digit += 1;
            } else {
                next += remainder;
            }
        }
        result.push(char::from(b'0' + digit));
        remainder = next;
        places += 1;
    }
    if remainder != 0 {
        result.push_str(&format!("… ({text})"));
    }
    result
}
#[cfg(test)]
mod tests {
    use super::exact;
    #[test]
    fn decimal_first_without_rounding_or_overflow() {
        for (raw, display) in [
            ("5/4", "1.25"),
            ("9/8", "1.125"),
            ("79/8", "9.875"),
            ("3/2", "1.5"),
            ("0/7", "0"),
            ("11/6", "1.8333… (11/6)"),
            ("2/6", "0.3333… (2/6)"),
            ("001.2500", "001.2500"),
            ("3/0", "3/0"),
            ("1/1024", "0.0009765625"),
        ] {
            assert_eq!(exact(raw), display);
        }
        let max = u128::MAX;
        assert_eq!(
            exact(&format!("{}/{max}", max - 1)),
            format!("0.9999… ({}/{max})", max - 1)
);
        assert_eq!(
            exact("1/170141183460469231731687303715884105728"),
            "0.0000000000000000000000000000000000000058774717541114375398436826861112283890933277838604376075437585313920862972736358642578125"
);
    }
}

/// The signed-in user's display choices (INTERFACE-019 part 1, STRUCTURE-014). One shared source for every place a
/// duration is shown, so a saved Time Units choice reaches all of them. Display only: nothing here is read back as
/// a value. Until preferences are loaded the old display ("8h") applies.
mod display {
    use sam_domain::{
        admin_preferences::{TimePeriods, Weekday},
        schedule::Calendar,
        user_preferences::{Calculations, Currency, DateCalendar, Dates, FinancialPeriods, OWN_DURATIONS, Settings, TimeUnit, TimeUnits, UnitScale, format_duration},
    };

    /// The loaded choices; nothing loaded is SAM's defaults.
    struct Prefs {
        current: Option<(UnitScale, TimeUnits, bool)>,
        periods: Option<FinancialPeriods>,
        dates: Option<Dates>,
        week_start: Option<Weekday>,
        retain_lag: bool,
        calculations: Option<Calculations>,
        new_activity_wizard: bool,
        units: Option<(UnitScale, TimeUnits, TimeUnits, sam_domain::user_preferences::UnitsPerTime)>,
        application: Option<sam_domain::user_preferences::Application>,
        analysis: Option<sam_domain::user_preferences::ResourceAnalysis>,
        role_profile: Option<sam_domain::user_preferences::RoleProfileOptions>,
        /// User Preferences > Currency (fmtsweep): how every money amount is shown.
        currency: Option<Currency>,
        /// The currency dictionary's base currency and each currency's symbol (Admin > Currencies), by ID.
        symbols: Option<(String, Vec<(String, String)>)>,
        /// The open project is planned in hours (`in_hours`).
        in_hours: bool,
    }
    const NOTHING_LOADED: Prefs = Prefs {
        current: None, periods: None, dates: None, week_start: None, retain_lag: false, calculations: None,
        // The standard default before any preferences are read: Add opens the New Activity wizard.
        new_activity_wizard: true, units: None, application: None, analysis: None, role_profile: None, currency: None, symbols: None,
        in_hours: false,
    };

    /// The application has one signed-in user and one workspace at a time, so one set of choices serves the process.
    #[cfg(not(any(test, feature = "test-state")))]
    static PREFS: std::sync::RwLock<Prefs> = std::sync::RwLock::new(NOTHING_LOADED);
    #[cfg(not(any(test, feature = "test-state")))]
    fn read<R>(f: impl FnOnce(&Prefs) -> R) -> R {
        f(&PREFS.read().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
    #[cfg(not(any(test, feature = "test-state")))]
    fn write(f: impl FnOnce(&mut Prefs)) {
        f(&mut PREFS.write().unwrap_or_else(std::sync::PoisonError::into_inner));
    }
    // starts see SAM's defaults.
    #[cfg(any(test, feature = "test-state"))]
    thread_local! {
        static PREFS: std::cell::RefCell<Prefs> = const { std::cell::RefCell::new(NOTHING_LOADED) };
    }
    #[cfg(any(test, feature = "test-state"))]
    fn read<R>(f: impl FnOnce(&Prefs) -> R) -> R {
        PREFS.with(|p| f(&p.borrow()))
    }
    #[cfg(any(test, feature = "test-state"))]
    fn write(f: impl FnOnce(&mut Prefs)) {
        PREFS.with(|p| f(&mut p.borrow_mut()));
    }

    pub fn dates() -> Option<Dates> {
        read(|p| p.dates.as_ref().map(|d| d.shown_in(sam_lang::spoken())))
    }

    /// Never `DateCalendar::Language`: what that stands for just now.
    pub fn calendar() -> DateCalendar {
        match read(|p| p.dates.as_ref().map(|d| d.calendar)) {
            None => DateCalendar::Gregorian,
            Some(DateCalendar::Language) => DateCalendar::of(sam_lang::spoken()),
            Some(chosen) => chosen,
        }
    }

    /// The Persian week begins on Saturday, whatever the workspace's first day is.
    pub fn week_start() -> Weekday {
        if calendar() == DateCalendar::Persian { return Weekday::Saturday; }
        read(|p| p.week_start).unwrap_or(Weekday::Sunday)
    }

    pub fn set_week_start(day: Weekday) {
        write(|p| p.week_start = Some(day));
    }

    pub fn periods() -> FinancialPeriods {
        read(|p| p.periods.clone()).unwrap_or_default()
    }

    pub fn calculations() -> Calculations {
        read(|p| p.calculations.clone()).unwrap_or_default()
    }

    pub fn retain_lag() -> bool { read(|p| p.retain_lag) }

    pub fn new_activity_wizard() -> bool { read(|p| p.new_activity_wizard) }

    /// The standard Units Format, Duration Format and Units/Time Format with the administrative scale: how
    /// assignment units and units per time are shown and typed.

    pub fn units() -> (UnitScale, TimeUnits, TimeUnits, sam_domain::user_preferences::UnitsPerTime) {
        read(|p| p.units.clone()).unwrap_or_else(|| {
            let periods: TimePeriods = sam_domain::admin_preferences::Settings::default().time_periods;
            let settings = Settings::default();
            (UnitScale::from_admin(&periods), settings.time_units.clone(), settings.durations().clone(), settings.units_per_time)
        })
    }

    pub fn application() -> sam_domain::user_preferences::Application {
        read(|p| p.application.clone()).unwrap_or_default()
    }

    pub fn analysis() -> sam_domain::user_preferences::ResourceAnalysis {
        read(|p| p.analysis.clone()).unwrap_or_default()
    }

    pub fn role_profile() -> sam_domain::user_preferences::RoleProfileOptions {
        read(|p| p.role_profile.clone()).unwrap_or_default()
    }

    pub fn set(settings: &Settings, time_periods: &TimePeriods) {
        write(|p| {
            p.retain_lag = settings.application.retain_lag_on_dissolve;
            p.new_activity_wizard = settings.assistance.use_new_activity_wizard;
            p.calculations = Some(settings.calculations.clone());
            p.current = Some((UnitScale::from_admin(time_periods), settings.durations().clone(), time_periods.use_assigned_calendar));
            p.periods = Some(settings.financial_periods.clone());
            p.dates = Some(settings.dates.clone());
            p.units = Some((UnitScale::from_admin(time_periods), settings.time_units.clone(), settings.durations().clone(), settings.units_per_time));
            p.application = Some(settings.application.clone());
            p.analysis = Some(settings.resource_analysis.clone());
            p.role_profile = Some(settings.role_profile.clone());
            p.currency = Some(settings.currency.clone());
        });
        tell_reports();
    }

    /// The dates in reports and messages follow the calendar too; in the Gregorian one they stay as SAM writes them, in Japanese, Chinese
    /// and Korean with the year first unless the person has another order.
    pub fn tell_reports() {
        sam_lang::show_days_in((calendar() == DateCalendar::Persian).then_some(day_as_chosen));
        sam_lang::keep_days(dates().is_some_and(|d| d.order != sam_domain::user_preferences::DateOrder::YearMonthDay));
    }

    fn day_as_chosen(year: i32, month: u32, day: u32) -> Option<String> {
        sam_domain::user_preferences::format_date(sam_domain::user_preferences::DateParts { year, month, day, hour: 0, minute: 0 }, &dates()?, false).ok()
    }

    /// A saved Admin Preferences > Time Periods change (hours per day, week, month, year; use assigned calendar),
    /// kept with the user's own Time Units (fmtsweep: durations and units shown at once after an Admin save).
    pub fn set_time_periods(time_periods: &TimePeriods) {
        write(|p| {
            let scale = UnitScale::from_admin(time_periods);
            if let Some((s, _, assigned)) = p.current.as_mut() {
                *s = scale.clone();
                *assigned = time_periods.use_assigned_calendar;
            }
            if let Some((s, _, _, _)) = p.units.as_mut() {
                *s = scale;
            }
        });
    }

    pub fn currency() -> Option<Currency> {
        read(|p| p.currency.clone())
    }

    pub fn base() -> String {
        read(|p| p.symbols.as_ref().map(|(base, _)| base.clone())).unwrap_or_else(|| sam_domain::currencies::Dictionary::default().base)
    }

    pub fn set_symbols(base: String, symbols: Vec<(String, String)>) {
        write(|p| p.symbols = Some((base, symbols)));
    }

    /// The symbol of currency `id` and whether it is the base currency; the built-in dictionary (USD, "$") until
    /// the workspace's dictionary is read.
    pub fn symbol(id: &str) -> (Option<String>, bool) {
        read(|p| match &p.symbols {
            Some((base, symbols)) => (symbols.iter().find(|(c, _)| c == id).map(|(_, s)| s.clone()), base == id),
            None => {
                let d = sam_domain::currencies::Dictionary::default();
                (d.get(id).map(|c| c.symbol.clone()), d.base == id)
            }
        })
    }

    pub fn minutes(minutes: i64) -> Option<String> {
        minutes_with_calendar(minutes, None)
    }

    /// SAM's own Durations Format, days without decimals, would show most of a project planned in hours as "0" and "1".
    /// While that project is open and nobody chose another format, its durations read "8h" and "4.5h".
    pub fn set_in_hours(on: bool) { write(|p| p.in_hours = on); }

    pub fn planned_in_hours() -> bool { read(|p| p.in_hours) }

    pub fn shows_hours() -> bool {
        read(|p| p.in_hours && p.current.as_ref().is_none_or(|(_, units, _)| *units == OWN_DURATIONS))
    }

    /// Hours with no more decimals than this duration needs; without minutes, whole ones.
    fn in_hours(minutes: i64) -> TimeUnits {
        let decimal_places = if minutes % 60 == 0 { 0 } else if minutes % 6 == 0 { 1 } else { 2 };
        TimeUnits { unit: TimeUnit::Hour, decimal_places, show_label: true, sub_unit: false }
    }

    /// The units `reading` gave, fitted to one duration.
    pub fn fitted(units: TimeUnits, minutes: i64) -> TimeUnits {
        if shows_hours() { in_hours(minutes) } else { units }
    }

    /// Whether most of these durations (minutes, with the calendar of each) are shorter than the day SAM shows them in.
    pub fn mostly_under_a_day(durations: impl Iterator<Item = (i64, [i64; 4])>) -> bool {
        let day = read(|p| p.current.as_ref().filter(|(_, _, assigned)| !assigned).and_then(|(scale, _, _)| scale.day_minutes()));
        let (mut under, mut all) = (0usize, 0usize);
        for (minutes, span) in durations.filter(|(minutes, _)| *minutes > 0) {
            all += 1;
            under += usize::from(minutes < day.unwrap_or(span[0]));
        }
        under * 2 > all
    }

    /// The scale and units a typed duration is read with: the loaded preferences, else the standard defaults (Duration
    /// Format Day, 8 h/day), so a field typed before preferences load still reads "5d" as five 8-hour days.
    pub fn reading(calendar: Option<&Calendar>) -> (UnitScale, TimeUnits) {
        let current = read(|p| p.current.clone());
        let (scale, units, assigned) = current.unwrap_or_else(|| {
            let periods: TimePeriods = sam_domain::admin_preferences::Settings::default().time_periods;
            (UnitScale::from_admin(&periods), Settings::default().durations().clone(), false)
        });
        let units = fitted(units, 0);
        match calendar.filter(|_| assigned) {
            Some(calendar) => (
                scale.with_calendar(
                    i64::from(calendar.hours_per_day.minutes()), i64::from(calendar.hours_per_week.minutes()),
                    i64::from(calendar.hours_per_month.minutes()), i64::from(calendar.hours_per_year.minutes()),
),
                units,
),
            None => (scale, units),
        }
    }

    pub fn minutes_with_calendar(minutes: i64, calendar: Option<&Calendar>) -> Option<String> {
        minutes_with_span(minutes, calendar.map(super::calendar_span))
    }

    /// As [`minutes_with_calendar`], with the calendar given by its day, week, month and year in minutes.
    pub fn minutes_with_span(minutes: i64, span: Option<[i64; 4]>) -> Option<String> {
        read(|p| {
            let (scale, units, assigned) = p.current.as_ref()?;
            let hours = (p.in_hours && *units == OWN_DURATIONS).then(|| in_hours(minutes));
            let units = hours.as_ref().unwrap_or(units);
            if let Some([day, week, month, year]) = span.filter(|_| *assigned) {
                return format_duration(minutes, &scale.with_calendar(day, week, month, year), units).ok();
            }
            format_duration(minutes, scale, units).ok()
        })
    }
}

/// A calendar's day, week, month and year in minutes: what sizes a day when Admin Preferences > Time Periods says to use
/// the activity's assigned calendar (kept per activity by the Activities table's rows, gantt::Rows::calendar_spans).
pub fn calendar_span(calendar: &sam_domain::schedule::Calendar) -> [i64; 4] {
    [
        i64::from(calendar.hours_per_day.minutes()), i64::from(calendar.hours_per_week.minutes()),
        i64::from(calendar.hours_per_month.minutes()), i64::from(calendar.hours_per_year.minutes()),
    ]
}

/// Decimal hours as a layout report or a stored calculation gives them (a duration or a float, possibly negative) in
/// table wrote report hours with an "h" and never followed the preference). `span` is the activity's calendar
/// ([`calendar_span`]) for Admin Preferences' "use assigned calendar". Text that is not hours keeps its "h".
pub fn hours_text(hours: &str, span: Option<[i64; 4]>) -> String {
    match sam_domain::work_time::parse_minutes(hours.trim()) {
        Ok(minutes) => display::minutes_with_span(minutes, span).unwrap_or_else(|| format!("{hours}h")),
        Err(_) => format!("{hours}h"),
    }
}

/// Assignment units (exact decimal hours, as stored) in the standard Units Format: the one source for every
/// place units are shown, so a saved Time Units choice reaches all of them. Text that is not hours is shown as it is.
/// Admin Preferences > Time Periods Hours/Month in tenths of an hour (a person month in the Function Point Estimation
/// window).
pub fn hours_per_month_tenths() -> u32 {
    let (scale, _, _, _) = display::units();
    u32::try_from(scale.minutes[4] / 6).ok().filter(|t| *t > 0).unwrap_or(sam_domain::top_down::DEFAULT_HOURS_PER_MONTH_TENTHS)
}

pub fn units(hours: &str) -> String {
    if hours.trim().is_empty() {
        return String::new();
    }
    let (scale, units, _, _) = display::units();
    sam_domain::user_preferences::format_units(hours, &scale, &units).unwrap_or_else(|_| hours.to_owned())
}

/// Assignment units as an editor shows them: every digit with the unit, so an unchanged value reads back the same.
pub fn units_for_edit(hours: &str) -> String {
    let (scale, units, _, _) = display::units();
    sam_domain::user_preferences::units_for_edit(hours, &scale, &units).unwrap_or_else(|_| hours.to_owned())
}

/// Typed assignment units read as the standard behaviour reads a units cell ("18.25", "2d", "40h"; a bare number in the Units Format's
/// unit) into exact decimal hours, the stored form. Typed hours keep their digits.
pub fn parse_units(text: &str) -> Result<String, String> {
    let (scale, units, _, _) = display::units();
    sam_domain::user_preferences::parse_units(text, &scale, &units)
}

/// Units per time (exact hours per hour) in the standard Units/Time Format: "50%" or "4h/d".
pub fn units_per_time(rate: &str) -> String {
    let (scale, units, durations, style) = display::units();
    sam_domain::user_preferences::format_units_per_time(rate, style, &scale, &units, &durations).unwrap_or_else(|_| format!("{rate} h/h"))
}

/// The user's Application preferences (Startup Window, grouping band labels, code display).
pub fn application() -> sam_domain::user_preferences::Application {
    display::application()
}

/// The user's Resource Analysis preferences beyond the role limit source.
pub fn resource_analysis() -> sam_domain::user_preferences::ResourceAnalysis {
    display::analysis()
}

/// The user's Role Profile Options: how a role's usage profile opens and draws.
pub fn role_profile_options() -> sam_domain::user_preferences::RoleProfileOptions {
    display::role_profile()
}

/// The user's Calculations preferences (RES-16): how adding, removing and replacing assignments treat the others.
pub fn assignment_calculations() -> sam_domain::user_preferences::Calculations {
    display::calculations()
}

/// The user's Application preference for Edit > Dissolve: keep the lags of the replaced links.
pub fn dissolve_retain_lag() -> bool {
    display::retain_lag()
}

/// The user's Assistance preference (ACTIVITIES-017): Add Activity opens the New Activity wizard.
pub fn use_new_activity_wizard() -> bool {
    display::new_activity_wizard()
}

/// Load the user's saved preferences (and the administrative time-period factors) into the shared display source.
pub fn set_display(settings: &sam_domain::user_preferences::Settings, time_periods: &sam_domain::admin_preferences::TimePeriods) {
    display::set(settings, time_periods);
}

/// Once for every project that is opened: whether it is planned in hours (its activities' original durations against
/// the day of their calendars).
pub fn open_project(input: &sam_domain::schedule::ProjectSnapshot) {
    let spans: std::collections::BTreeMap<&str, [i64; 4]> = input.calendars().map(|c| (c.id.as_str(), calendar_span(c))).collect();
    let on = display::mostly_under_a_day(input.activities.iter().filter_map(|a| Some((i64::from(a.duration_hours.minutes()), *spans.get(a.calendar.as_str())?))));
    display::set_in_hours(on);
}

/// Most activities of the open project are shorter than a day, whatever format its durations are shown in.
pub fn planned_in_hours() -> bool {
    display::planned_in_hours()
}

/// Durations are in hours because of the project, not because the user chose so (User Preferences says it).
pub fn shows_hours_for_this_project() -> bool {
    display::shows_hours()
}

/// A saved Admin Preferences > Time Periods change reaches every duration and unit shown, with the user's own Time
/// Units kept (fmtsweep).
pub fn set_time_periods(time_periods: &sam_domain::admin_preferences::TimePeriods) {
    display::set_time_periods(time_periods);
}

/// The currency dictionary (Admin > Currencies) the amounts are shown with: each currency's symbol and the base
/// currency. A saved dictionary reaches every amount at once (fmtsweep).
pub fn set_currencies(dictionary: &sam_domain::currencies::Dictionary) {
    display::set_symbols(dictionary.base.clone(), dictionary.currencies.iter().map(|c| (c.id.clone(), c.symbol.clone())).collect());
}

/// A stored money amount (exact decimal text such as "-1234.5", or an exact fraction "n/d") of currency `currency`
/// in the user's Currency format (User Preferences > Currency: symbol, decimal places, digit grouping, decimal
/// Display only: the amount is rounded half away from zero in the text alone. The symbol is the dictionary's;
/// SAM never converts between currencies, so an amount that is not in the base currency always names its currency
/// (its symbol, or its ID when it has none), even with Show currency symbol off. Until the preferences are loaded,
/// and for text that is not an amount, the old "USD 1234.5" text is shown.
pub fn money(currency: &str, amount: &str) -> String {
    let plain = || format!("{currency} {}", signed_exact(amount)).trim_start().to_owned();
    let Some(mut prefs) = display::currency() else { return plain() };
    let Some(decimal) = decimal_digits(amount.trim(), prefs.decimal_places.min(4) + 1) else { return plain() };
    let (symbol, base) = display::symbol(currency);
    let symbol = match symbol.filter(|s| !s.is_empty()) {
        _ if currency.is_empty() => {
            prefs.show_symbol = false;
            String::new()
        }
        Some(symbol) => symbol,
        None => format!("{currency} "),
    };
    if !base && !currency.is_empty() {
        prefs.show_symbol = true;
    }
    sam_domain::user_preferences::format_amount(&decimal, &symbol, &prefs).unwrap_or_else(|_| plain())
}

/// A typed amount read back to SAM's stored decimal form (fmtsweep): the currency symbol or ID and the digit grouping
/// dropped, and a decimal comma read as the point when User Preferences > Currency uses one, so an amount shown by
/// [`money`] reads back as it was ("$1,234.50" or "1.234,50" give "1234.50"; "-" or parentheses keep the sign).
pub fn amount_typed(text: &str) -> String {
    let comma = display::currency().is_some_and(|c| c.decimal_comma);
    let negative = text.contains('-') || (text.contains('(') && text.contains(')'));
    let body: String = text
.chars()
.filter_map(|c| match c {
            '0'..='9' => Some(c),
            ',' if comma => Some('.'),
            '.' if !comma => Some('.'),
            _ => None,
        })
.collect();
    if negative && !body.is_empty() { format!("-{body}") } else { body }
}

/// The currency dictionary's base currency (Admin > Currencies): what an amount stored without a currency (a Cost
/// field) is shown in; USD until the dictionary is read.
pub fn base_currency() -> String {
    display::base()
}

/// [`money`] of an optional amount; `missing` when there is none.
pub fn money_or(m: Option<&sam_domain::costs::Money>, missing: &str) -> String {
    m.map_or_else(|| missing.to_owned(), |m| money(&m.currency, &m.amount))
}

/// [`money`] of an optional exact (possibly fractional) amount; `missing` when there is none.
pub fn exact_money_or(m: Option<&sam_domain::dated_costs::ExactMoney>, missing: &str) -> String {
    m.map_or_else(|| missing.to_owned(), |m| money(&m.currency, &m.amount))
}

/// A report's money cell in the user's Currency format: "<currency> <amount>" as [`money_text`], a bare amount in the
/// base currency (Budgeted Total Cost of an activity with no cost lines: "0", the standard $0.00).
pub fn money_cell(text: &str) -> String {
    if text.trim().contains(' ') { money_text(text) } else { money(&base_currency(), text.trim()) }
}

/// A money text a report already wrote as "<currency> <amount>" (or "<amount> <currency>"), in the user's Currency
/// format; any other text is shown as it came.
pub fn money_text(text: &str) -> String {
    let Some((a, b)) = text.trim().split_once(' ') else { return text.to_owned() };
    let amount = |s: &str| decimal_digits(s, 1).is_some();
    match (amount(a), amount(b)) {
        (false, true) if !b.contains(' ') => money(a, b),
        (true, false) if !b.contains(' ') => money(b, a),
        _ => text.to_owned(),
    }
}

/// `-` and [`exact`] of the magnitude.
fn signed_exact(amount: &str) -> String {
    match amount.strip_prefix('-') {
        Some(magnitude) => format!("-{}", exact(magnitude)),
        None => exact(amount),
    }
}

/// An exact decimal or fraction ("-11/6") as decimal text with at most `digits` fraction digits, cut (not rounded):
/// enough for the formatter to round half away from zero exactly at `digits - 1` places. None for anything else.
fn decimal_digits(amount: &str, digits: u32) -> Option<String> {
    let (negative, body) = amount.strip_prefix('-').map_or((false, amount), |rest| (true, rest));
    let sign = if negative { "-" } else { "" };
    let Some((n, d)) = body.split_once('/') else {
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        let digits_only = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !digits_only(whole) || !digits_only(fraction) || (body.contains('.') && fraction.is_empty()) {
            return None;
        }
        return Some(format!("{sign}{body}"));
    };
    let (n, d) = (n.parse::<u128>().ok()?, d.parse::<u128>().ok()?);
    if d == 0 {
        return None;
    }
    let mut text = format!("{sign}{}", n / d);
    let mut remainder = n % d;
    if remainder != 0 && digits > 0 {
        text.push('.');
        for _ in 0..digits {
            // remainder * 10 / d without overflow (remainder < d).
            let (mut next, mut digit) = (0u128, 0u8);
            for _ in 0..10 {
                if next >= d - remainder {
                    next -= d - remainder;
                    digit += 1;
                } else {
                    next += remainder;
                }
            }
            text.push(char::from(b'0' + digit));
            remainder = next;
        }
    }
    Some(text)
}

/// A stored date or date and time ("2026-11-02", "2026-11-02 08:00", the XML form) in the user's Dates format (User
/// Preferences > Dates: order, month names, 4-digit year, leading zeros, separator, time, 12 or 24 hour, minutes;
/// fmtsweep). Text that is not a date, and every date until the preferences are loaded, is shown as stored.
pub fn date(stored: &str) -> String {
    crate::date_picker::shown(stored, crate::date_picker::Kind::DateOptionalTime, date_format().as_ref())
}

/// A calendar day (a printed date) in the user's Dates format without a time; SAM's "dd-Mon-yy" until the
/// preferences are loaded (fmtsweep).
pub fn day_text(day: chrono::NaiveDate) -> String {
    match date_format() {
        Some(dates) => {
            use chrono::Datelike;
            let parts = sam_domain::user_preferences::DateParts { year: day.year(), month: day.month(), day: day.day(), hour: 0, minute: 0 };
            crate::lang::day(sam_domain::user_preferences::format_date(parts, &dates, false).unwrap_or_else(|_| day.format("%d-%b-%y").to_string()))
        }
        None => crate::lang::day(day.format("%d-%b-%y").to_string()),
    }
}

/// A whole clock hour (a shift period's start, 0 to 23) in the user's clock: "08:00", or "08:00 AM" with the 12 hour
/// Dates preference (fmtsweep).
pub fn clock_hour(hour: impl Into<u32>) -> String {
    let hour = hour.into();
    match chrono::NaiveTime::from_hms_opt(hour, 0, 0) {
        Some(time) => crate::date_picker::hour_text(time, date_format().as_ref()),
        None => format!("{hour:02}:00"),
    }
}

/// As [`date`], with the time shown even when the Dates preferences hide times: for SAM's messages that are about
/// the time of day (a rounded constraint, an allocation window).
pub fn date_time(stored: &str) -> String {
    let dates = date_format().map(|mut d| {
        d.show_time = true;
        d
    });
    crate::date_picker::shown(stored, crate::date_picker::Kind::DateOptionalTime, dates.as_ref())
}

#[cfg(not(any(test, feature = "test-state")))]
static RATE_TYPES: std::sync::RwLock<Option<[String; 5]>> = std::sync::RwLock::new(None);
// r19: per test thread, as the preferences above (a test that renamed the rate types renamed them in other tests' lists).
#[cfg(any(test, feature = "test-state"))]
thread_local! {
    static RATE_TYPES: std::cell::RefCell<Option<[String; 5]>> = const { std::cell::RefCell::new(None) };
}

/// Admin Preferences > Rate Types: the five titles lists wherever a rate type is chosen; the standard defaults,
/// "Price / Unit" to "Price / Unit5", until the preferences are loaded.
pub fn rate_types() -> [String; 5] {
    #[cfg(not(any(test, feature = "test-state")))]
    let saved = RATE_TYPES.read().ok().and_then(|r| r.clone());
    #[cfg(any(test, feature = "test-state"))]
    let saved = RATE_TYPES.with(|r| r.borrow().clone());
    saved.unwrap_or_else(|| sam_domain::admin_preferences::Settings::default().rate_types)
}

/// A saved Admin Preferences change reaches the rate type lists at once.
pub fn set_rate_types(titles: [String; 5]) {
    #[cfg(not(any(test, feature = "test-state")))]
    if let Ok(mut r) = RATE_TYPES.write() {
        *r = Some(titles);
    }
    #[cfg(any(test, feature = "test-state"))]
    RATE_TYPES.with(|r| *r.borrow_mut() = Some(titles));
}

/// The signed-in user's Dates preferences (User Preferences > Dates), the one format every date field shows; none
/// until preferences are loaded, when fields show dates as stored (date_picker.rs).
pub fn date_format() -> Option<sam_domain::user_preferences::Dates> {
    display::dates()
}

/// The calendar dates are shown in (User Preferences > Dates); see `shown_calendar`.
pub fn date_calendar() -> sam_domain::user_preferences::DateCalendar {
    display::calendar()
}

/// SAM speaks another language: a calendar nobody chose goes with it, in reports and messages too.
pub fn language_changed() { display::tell_reports(); }

/// Admin Preferences > General > first day of week, the first column of every calendar; Sunday (the standard default) until
/// the preferences are loaded.
pub fn first_day_of_week() -> sam_domain::admin_preferences::Weekday {
    display::week_start()
}

/// A saved Admin Preferences change reaches the calendars at once.
pub fn set_first_day_of_week(day: sam_domain::admin_preferences::Weekday) {
    display::set_week_start(day);
}

/// The user's displayed financial-period range (INTERFACE-019 part 3, MAIN-18); open until preferences are loaded.
pub fn financial_periods() -> sam_domain::user_preferences::FinancialPeriods {
    display::periods()
}

/// A stored duration shown in the user's unit.
pub fn duration(hours: sam_domain::work_time::Hours) -> String {
    display::minutes(i64::from(hours.minutes())).unwrap_or_else(|| format!("{hours}h"))
}

pub fn activity_duration(document: &sam_domain::workspace::ProjectDocument, activity: &sam_domain::schedule::Activity, hours: sam_domain::work_time::Hours) -> String {
    let calendar = document.input.calendar_by_id(&activity.calendar);
    display::minutes_with_calendar(i64::from(hours.minutes()), calendar).unwrap_or_else(|| format!("{hours}h"))
}

/// A duration of `minutes` working minutes (possibly negative) in the user's Duration Format, no sign added
/// (fmtsweep: spans, delays and floats reports give in minutes).
pub fn duration_minutes(minutes: i64) -> String {
    display::minutes(minutes).unwrap_or_else(|| format!("{}h", sam_domain::work_time::format_minutes(minutes)))
}

/// Whole or decimal hours of work (assignment units, labor units, a usage cell) in the user's Units Format; for
/// numbers a report gives as `f64` or an integer. Prefer [`units`] for exact stored text.
pub fn units_number(hours: impl std::fmt::Display) -> String {
    units(&hours.to_string())
}

/// A signed duration (a delta) in the user's unit with its sign: "+2d", "-0.5d", "0d" (TIME-UNITS, B24).
pub fn signed_duration(minutes: i64) -> String {
    match display::minutes(minutes) {
        Some(text) if minutes > 0 => format!("+{text}"),
        Some(text) => text,
        None => format!("{:+}h", sam_domain::work_time::SignedHours::from_minutes(minutes as i32)),
    }
}

/// A float threshold the way the standard behaviour draws its three float boxes (Schedule Options and Project Settings "Total Float less
/// than or equal to", Level Resources "Preserve minimum float when leveling"): whole hours with "h" whatever the user's
/// time unit.
pub fn float_hours(hours: i64) -> String {
    format!("{hours}h")
}

/// A working time in the user's unit with the unit always written ("5d", "-2d", "12h"), for words and lists where a bare number would
/// not say what it counts.
pub fn time_with_unit(minutes: i64) -> String {
    let text = duration_for_edit(minutes.abs(), None);
    if minutes < 0 { format!("-{text}") } else { text }
}

/// A relationship lag in the user's unit (TIME-UNITS, B24).
pub fn lag(lag: sam_domain::work_time::SignedHours) -> String {
    display::minutes(i64::from(lag.minutes())).unwrap_or_else(|| format!("{lag}h"))
}

/// The units [`duration_reading`] gave, with the decimals this duration needs in a project shown in hours.
pub fn units_fitted(units: sam_domain::user_preferences::TimeUnits, minutes: i64) -> sam_domain::user_preferences::TimeUnits {
    display::fitted(units, minutes)
}

/// The scale and units a typed duration is read with (the loaded preferences, else SAM's defaults).
pub fn duration_reading(calendar: Option<&sam_domain::schedule::Calendar>) -> (sam_domain::user_preferences::UnitScale, sam_domain::user_preferences::TimeUnits) {
    display::reading(calendar)
}

/// A duration in the user's unit as a field shows it for editing, with the unit label so it reads back exactly
/// (the activity's calendar sizes a day when Admin Preferences say so).
pub fn duration_for_edit(minutes: i64, calendar: Option<&sam_domain::schedule::Calendar>) -> String {
    let (scale, units) = display::reading(calendar);
    let mut units = display::fitted(units, minutes);
    units.show_label = true;
    sam_domain::user_preferences::format_duration(minutes, &scale, &units)
.unwrap_or_else(|_| format!("{}h", sam_domain::work_time::format_minutes(minutes)))
}

/// A typed duration read the way the standard behaviour reads it ("5d", "40h", "2w", "1.5mo", or a bare number in the user's unit),
/// to the minute. Negative durations are refused.
pub fn parse_duration(text: &str, calendar: Option<&sam_domain::schedule::Calendar>) -> Result<i64, String> {
    let (scale, units) = display::reading(calendar);
    sam_domain::user_preferences::parse_duration(text, &scale, &units)
}

/// A typed lag, as [`parse_duration`] with an optional sign ("-2d").
pub fn parse_signed_duration(text: &str, calendar: Option<&sam_domain::schedule::Calendar>) -> Result<i64, String> {
    let (scale, units) = display::reading(calendar);
    sam_domain::user_preferences::parse_signed_duration(text, &scale, &units)
}

/// Whole stored hours (u32 fields such as the default duration and reviewed remaining hours) in the user's unit.
pub fn whole_hours(hours: u32) -> String {
    display::minutes(i64::from(hours) * 60).unwrap_or_else(|| format!("{hours}h"))
}

/// A duration given as decimal hours text (shared project answers) shown in the user's unit; text that is not
/// hours is shown as it came.
pub fn duration_text(hours: &str) -> String {
    match sam_domain::work_time::parse_minutes(hours) {
        Ok(minutes) => display::minutes(minutes).unwrap_or_else(|| format!("{hours}h")),
        Err(_) => format!("{hours}h"),
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;
    use sam_domain::{admin_preferences::Settings as Admin, user_preferences::{Settings, TimeUnit}, work_time::Hours};

    #[test]
    fn report_hours_follow_the_duration_format_and_the_assigned_calendar() {
        use sam_domain::user_preferences::TimeUnits;
        let mut settings = Settings::default();
        // These checks read the unit label ("40h"); the standard factory Time Units show none.
        settings.time_units.show_label = true;
        // The default Duration Format is Day (the 25.12 release); a record without one follows the Units Format (Hour).
        settings.duration_format = None;
        let mut periods = Admin::default().time_periods;
        set_display(&settings, &periods);
        assert_eq!(hours_text("40", None), "40h");
        // Duration Format Day (the standard behaviour: 40h -> 5d at 8 h/day): every report duration and float follows at once.
        settings.duration_format = Some(TimeUnits { unit: TimeUnit::Day, ..settings.time_units.clone() });
        set_display(&settings, &periods);
        assert_eq!(hours_text("40", None), "5d");
        assert_eq!(hours_text("-16", None), "-2d", "a negative float");
        assert_eq!(hours_text("not hours", None), "not hoursh");
        // Use assigned calendar: a 10-hour day calendar sizes the day.
        let ten = [600, 3000, 13_000, 156_000];
        // Admin Preferences now opens with "use assigned calendar" on (the standard default); the span counts only while it is.
        periods.use_assigned_calendar = false;
        set_display(&settings, &periods);
        assert_eq!(hours_text("40", Some(ten)), "5d", "the span counts only with use assigned calendar");
        periods.use_assigned_calendar = true;
        set_display(&settings, &periods);
        assert_eq!(hours_text("40", Some(ten)), "4d");
        assert_eq!(hours_text("40", None), "5d");
    }

    /// fmtsweep: money, dates and clock hours follow User Preferences once loaded; SAM's old texts until then.
    #[test]
    fn money_dates_and_hours_follow_the_saved_preferences() {
        use sam_domain::user_preferences::{DateOrder, NegativeStyle};
        // Nothing loaded: the old texts.
        assert_eq!(money("CAD", "1234.5"), "CAD 1234.5");
        assert_eq!(money("CAD", "-11/6"), "CAD -1.8333… (11/6)");
        assert_eq!(date("2026-11-02 08:00"), "2026-11-02 08:00");
        assert_eq!(day_text(chrono::NaiveDate::from_ymd_opt(2026, 11, 23).unwrap()), "23-Nov-26");
        let mut settings = Settings::default();
        set_display(&settings, &Admin::default().time_periods);
        set_currencies(&sam_domain::currencies::Dictionary::default());
        // The standard defaults: symbol, 2 decimals, grouping, minus; dd-Mon-yy without the time.
        assert_eq!(money("USD", "1234567.895"), "$1,234,567.90");
        assert_eq!(money("USD", "-0.004"), "$0.00", "a value that rounds to zero has no sign");
        assert_eq!(money("USD", "11/6"), "$1.83", "a fraction rounds half away from zero in the text alone");
        assert_eq!(money("USD", "-5/2"), "-$2.50");
        assert_eq!(money("CAD", "2"), "CAD 2.00", "a currency without a known symbol is named");
        assert_eq!(money("", "2"), "2.00", "no currency: no symbol");
        assert_eq!(money("USD", "not money"), "USD not money", "text that is not an amount is shown as it came");
        assert_eq!(money_text("USD 12.5"), "$12.50");
        assert_eq!(money_text("12.5 USD"), "$12.50");
        assert_eq!(money_text("none"), "none");
        assert_eq!(date("2026-11-02 08:00"), "02-Nov-26");
        assert_eq!(date("2026-11-02"), "02-Nov-26");
        assert_eq!(date("DD-2w"), "DD-2w", "not a date: as stored");
        assert_eq!(date_time("2026-11-02 08:00"), "02-Nov-26 08:00", "a message about a time keeps it");
        assert_eq!(crate::gantt::display_date("2026-11-02 08:00", true), "02-Nov-26 A");
        assert_eq!(crate::gantt::display_date_time("2026-11-02 13:30", false), "02-Nov-26 13:30");
        assert_eq!(clock_hour(8u8), "08:00");
        // Saved choices: Year-Month-Day with 4 digits and the 12-hour time; decimal comma, parentheses, no symbol.
        settings.dates.order = DateOrder::YearMonthDay;
        settings.dates.year_digits = 4;
        settings.dates.month_names = false;
        settings.dates.separator = "/".into();
        settings.dates.show_time = true;
        settings.dates.clock_24_hour = false;
        settings.currency.decimal_comma = true;
        settings.currency.negative = NegativeStyle::Parentheses;
        settings.currency.show_symbol = false;
        settings.currency.decimal_places = 1;
        set_display(&settings, &Admin::default().time_periods);
        assert_eq!(date("2026-11-02 13:30"), "2026/11/02 01:30 PM");
        assert_eq!(day_text(chrono::NaiveDate::from_ymd_opt(2026, 11, 23).unwrap()), "2026/11/23");
        assert_eq!(clock_hour(13u8), "01:00 PM");
        assert_eq!(money("USD", "-1234.56"), "(1.234,6)");
        assert_eq!(money("CAD", "1234.56"), "CAD 1.234,6", "another currency keeps its name with the symbol off");
        assert_eq!(amount_typed("(1.234,6)"), "-1234.6");
        assert_eq!(amount_typed("$1,234.50"), "1.23450", "with a decimal comma the point is grouping");
    }

    /// fmtsweep: an Admin Preferences > Time Periods save keeps the user's own Time Units and resizes every unit.
    #[test]
    fn a_time_periods_save_keeps_the_users_units() {
        let mut periods = Admin::default().time_periods;
        // The 25.12 release's factory Time Units show no label: Durations Format Day, Show Duration label unchecked, Example 10
        //.
        // The display is the test thread's own (rate_display::display under cfg(test)), never this machine's saved
        // preferences.
        set_display(&Settings::default(), &periods);
        assert_eq!(hours_text("40", None), "5", "The standard Duration Format Day at 8 h/day, no label");
        // The rest reads the labels, which the user turns on.
        let mut settings = Settings::default();
        settings.time_units.show_label = true;
        if let Some(d) = settings.duration_format.as_mut() {
            d.show_label = true;
        }
        set_display(&settings, &periods);
        assert_eq!(hours_text("40", None), "5d", "The standard Duration Format Day at 8 h/day");
        periods.hours_per_day_tenths = 100;
        set_time_periods(&periods);
        assert_eq!(hours_text("40", None), "4d");
        assert_eq!(duration_minutes(600), "1d");
        assert_eq!(units("40"), "40h", "the Units Format stays Hour");
        assert_eq!(units_number(16u32), "16h");
    }

    #[test]
    fn the_saved_time_unit_reaches_every_duration_shown() {
        let mut settings = Settings::default();
        settings.time_units.show_label = true; // The standard factory Time Units show no label
        // A record without a Duration Format follows its time unit (the default record has Day, the 25.12 release).
        settings.duration_format = None;
        set_display(&settings, &Admin::default().time_periods);
        assert_eq!(duration(Hours::from_whole(8)), "8h");
        assert_eq!(duration_text("8"), "8h");
        settings.time_units.unit = TimeUnit::Day;
        settings.time_units.decimal_places = 1;
        set_display(&settings, &Admin::default().time_periods);
        assert_eq!(duration(Hours::from_whole(12)), "1.5d");
        assert_eq!(duration_text("12"), "1.5d");
        assert_eq!(duration_text("not hours"), "not hoursh");
        let mut doc = sam_commands::new_document("CAL", "Calendar factors", "2026-11-02 08:00").unwrap();
        let mut session = sam_commands::Session::new(doc).unwrap();
        session.execute(sam_commands::Command::UpsertActivity {
            previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 12,
        }).unwrap();
        doc = session.document().clone();
        doc.input.calendar.hours_per_day = Hours::from_whole(6);
        let activity = &doc.input.activities[0];
        let mut periods = Admin::default().time_periods;
        periods.use_assigned_calendar = true;
        set_display(&settings, &periods);
        assert_eq!(activity_duration(&doc, activity, Hours::from_whole(12)), "2.0d");
        periods.use_assigned_calendar = false;
        set_display(&settings, &periods);
        assert_eq!(activity_duration(&doc, activity, Hours::from_whole(12)), "1.5d");
        settings.financial_periods.from = "2026-02-01".into();
        set_display(&settings, &Admin::default().time_periods);
        assert_eq!(financial_periods().from, "2026-02-01");
    }

    /// A project planned in hours showed "0" and "1" days; it reads in hours until somebody chooses a format.
    #[test]
    fn a_project_planned_in_hours_is_shown_in_hours() {
        use sam_domain::user_preferences::TimeUnits;
        let project = |hours: &[u32]| {
            let mut session = sam_commands::Session::new(sam_commands::new_document("SHUT", "Shutdown", "2026-11-02 08:00").unwrap()).unwrap();
            for (i, duration_hours) in hours.iter().enumerate() {
                session.execute(sam_commands::Command::UpsertActivity { previous_id: None, id: format!("A{i}"), name: "A".into(), wbs: "ROOT".into(), duration_hours: (*duration_hours).max(1) }).unwrap();
            }
            let mut input = session.document().input.clone();
            for (activity, hours) in input.activities.iter_mut().zip(hours) { activity.duration_hours = Hours::from_whole(*hours); }
            input
        };
        let mut settings = Settings::default();
        let periods = Admin::default().time_periods;
        set_display(&settings, &periods);
        open_project(&project(&[4, 6, 16]));
        assert!(shows_hours_for_this_project());
        assert_eq!(duration(Hours::from_whole(4)), "4h");
        assert_eq!(duration_minutes(270), "4.5h");
        assert_eq!(duration_for_edit(270, None), "4.5h");
        assert_eq!(parse_duration("6", None), Ok(360), "a number alone is hours, as shown");
        assert_eq!(parse_duration("2d", None), Ok(960));
        // One more project, planned in days: nothing changes there, milestones do not count.
        open_project(&project(&[8, 40, 4, 0, 0]));
        assert!(!shows_hours_for_this_project());
        assert_eq!(duration(Hours::from_whole(40)), "5");
        // Whoever chose a format keeps it.
        open_project(&project(&[4, 6, 16]));
        settings.duration_format = Some(TimeUnits { unit: TimeUnit::Day, decimal_places: 2, show_label: true, sub_unit: false });
        set_display(&settings, &periods);
        assert_eq!(duration(Hours::from_whole(4)), "0.50d");
        assert!(!shows_hours_for_this_project());
    }
}
