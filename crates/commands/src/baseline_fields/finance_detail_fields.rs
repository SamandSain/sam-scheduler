//! DD-10 finance detail fields.

use super::catalog::{Selection, field};
use super::{Field, Metric::*, Rule::Current as now, Subject::*, Unit};

pub(super) const DD10_FIELDS: [Field; 18] = [
    field!(
        "dd10.decimal_digits",
        "Decimal Digits",
        &[CurrencyDefinition],
        Count,
        Current,
        now(DecimalDigits),
        unverified_description
),
    field!(
        "dd10.report_default_format",
        "Default Format",
        &[ReportDefinition],
        Text,
        Current,
        now(ReportDefaultFormat),
        unverified_description
),
    field!(
        "dd10.latitude",
        "Latitude",
        &[Location],
        Degrees,
        Current,
        now(Latitude),
        unverified_description
),
    field!(
        "dd10.location_name",
        "Location",
        &[Location],
        Text,
        Current,
        now(LocationName),
        unverified_description
),
    field!(
        "dd10.longitude",
        "Longitude",
        &[Location],
        Degrees,
        Current,
        now(Longitude),
        unverified_description
),
    field!(
        "dd10.matrix_size",
        "Matrix Size",
        &[RiskMatrix],
        Text,
        Current,
        now(MatrixSize),
        unverified_description
),
    field!(
        "dd10.maximum_code_value_weight",
        "Maximum Code Value Weight",
        &[ProjectCodeType],
        Number,
        Current,
        now(MaximumCodeValueWeight),
        unverified_description
),
    field!(
        "dd10.net_present_value",
        "Net Present Value",
        &[Project],
        Currency,
        Current,
        now(NetPresentValue),
        vendor_formula
),
    field!(
        "dd10.overhead_regular_overtime",
        "Overhead Reg/OT",
        &[Timesheet],
        Hours,
        Current,
        now(OverheadRegularOvertime),
        unverified_description
),
    field!(
        "dd10.payback_period",
        "Payback Period",
        &[Project],
        WorkingDays,
        Current,
        now(PaybackPeriod),
        vendor_formula
),
    field!(
        "dd10.project_score",
        "Project Score",
        &[Project],
        Number,
        Current,
        now(ProjectScore),
        unverified_description
),
    field!(
        "dd10.return_on_investment",
        "Return on Investment",
        &[Project],
        Percent,
        Current,
        now(ReturnOnInvestment),
        vendor_formula
),
    field!(
        "dd10.strategic_priority",
        "Strategic Priority",
        &[Project],
        Count,
        Current,
        now(StrategicPriority),
        unverified_description
),
    field!(
        "dd10.standard_work_week_day_hours",
        "Total Hours (Standard Work Week)",
        &[CalendarDay],
        Hours,
        Current,
        now(StandardWorkWeekDayHours),
        unverified_description
),
    field!(
        "dd10.project_udf_type",
        "UDF Type (Project UDFs)",
        &[UserFieldDefinition],
        Text,
        Current,
        now(ProjectUdfType),
        unverified_description
),
    field!(
        "dd10.under_overallocated",
        "Under/Overallocated field",
        &[ResourcePeriod],
        AssignmentUnits,
        Current,
        now(UnderOverallocated),
        vendor_formula
),
    field!(
        "dd10.user_defined_field_value",
        "User Defined Field Value",
        &[UserFieldValue],
        Text,
        Current,
        now(UserDefinedFieldValue),
        unverified_description
),
    field!(
        "dd10.weight_percent",
        "Weight Percent",
        &[ProjectCodeType],
        Percent,
        Current,
        now(WeightPercent),
        unverified_description
),
];

use super::{Cell, Row, Subject, Values, amounts, row};
use sam_domain::{
    baselines::BaselineSlot, currencies::Dictionary, finance::Record, schedule::Calendar,
    subject_udf, work_time::format_minutes, workspace::ProjectDocument,
};

pub(super) fn add_investment_returns(values: &mut Values) {
    let npv = values
.money(PresentValueBenefit)
.zip(values.money(PresentValueSpending))
.and_then(|(benefit, spending)| amounts::money_difference(benefit, spending));
    let roi = npv
.as_ref()
.zip(values.money(PresentValueSpending))
.and_then(|(npv, spending)| amounts::ratio(&npv.amount, &spending.amount, 100));
    values.put(NetPresentValue, npv.map(Cell::Money));
    values.put(ReturnOnInvestment, roi.map(Cell::Exact));
}

pub(super) fn add_matrix_row(rows: &mut Vec<Row>, doc: &ProjectDocument, slot: BaselineSlot) {
    if let Ok(matrix) = sam_domain::risk::matrix_of(doc) {
        let size = format!("{} x {}", matrix.probability.len(), matrix.impact.len());
        rows.push(current_row(
            Subject::RiskMatrix,
            &doc.input.project.id,
            MatrixSize,
            Cell::Text(size),
            slot,
));
    }
}

pub(super) fn budget_change_rows(rows: &mut Vec<Row>, records: &[Record], slot: BaselineSlot) {
    for record in records {
        if let Record::BudgetLog { id, .. } = record {
            rows.push(current_row(
                Subject::BudgetChange,
                id,
                ChangeNumber,
                Cell::Text(id.clone()),
                slot,
));
        }
    }
}

pub fn currency_rows(dictionary: &Dictionary, slot: BaselineSlot) -> Vec<Row> {
    dictionary
.currencies
.iter()
.map(|currency| {
            current_row(
                Subject::CurrencyDefinition,
                &currency.id,
                DecimalDigits,
                Cell::Integer(i64::from(currency.appearance.decimal_places)),
                slot,
)
        })
.collect()
}

pub(super) fn calendar_rows(rows: &mut Vec<Row>, calendar: &Calendar, slot: BaselineSlot) {
    let clock_minutes = |time: &str| -> Option<i64> {
        if time == "24:00" {
            return Some(24 * 60);
        }
        use chrono::Timelike;
        let time = chrono::NaiveTime::parse_from_str(time, "%H:%M").ok()?;
        Some(i64::from(time.hour() * 60 + time.minute()))
    };
    for day in 1..=7 {
        let shifts = if calendar.working_weekdays.contains(&day) {
            calendar
.weekday_intervals
.get(&day)
.unwrap_or(&calendar.work_intervals)
.as_slice()
        } else {
            &[]
        };
        let total = shifts.iter().try_fold(0, |minutes, [start, finish]| {
            Some(minutes + clock_minutes(finish)? - clock_minutes(start)?)
        });
        if let Some(total) = total {
            let id = format!("{}/{day}", calendar.id);
            rows.push(current_row(
                Subject::CalendarDay,
                &id,
                StandardWorkWeekDayHours,
                Cell::Exact(format_minutes(total)),
                slot,
));
        }
    }
}

pub(super) fn user_field_rows(
    rows: &mut Vec<Row>,
    doc: &ProjectDocument,
    slot: BaselineSlot,
    may_read_costs: bool,
) {
    let Ok(fields) = subject_udf::Fields::read(doc) else {
        return;
    };
    for definition in &fields.definitions {
        if definition.subject == subject_udf::Subject::Project {
            rows.push(current_row(
                Subject::UserFieldDefinition,
                &definition.id,
                ProjectUdfType,
                Cell::Text("Manual".into()),
                slot,
));
        }
    }
    for value in &fields.values {
        let Some(definition) = fields.definition(value.subject, &value.field_id) else {
            continue;
        };
        if !may_read_costs && definition.data_type == subject_udf::DataType::Cost {
            continue;
        }
        // The stored spelling carries exact numbers and dates. The field definition
        // owns interpretation and validation of each value.
        let key = format!(
            "{}:{}/{}",
            definition.subject.label(),
            value.subject_id,
            value.field_id
);
        rows.push(current_row(
            Subject::UserFieldValue,
            &key,
            UserDefinedFieldValue,
            Cell::Text(value.value.clone()),
            slot,
));
    }
}

fn current_row(
    subject: Subject,
    id: &str,
    metric: super::Metric,
    cell: Cell,
    slot: BaselineSlot,
) -> Row {
    let mut values = Values::default();
    values.put(metric, Some(cell));
    let mut row = row(subject, id, None, None, Some(values));
    row.resolve_fields(slot, None, false);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::dated_costs::ExactMoney;

    #[test]
    fn returns_require_known_currency_compatible_present_values() {
        let pv = |currency: &str, amount: &str| {
            Cell::Money(ExactMoney {
                currency: currency.into(),
                amount: amount.into(),
            })
        };
        for (currency, spending, expected_npv, expected_roi) in [
            ("USD", "1000000", Some("200000"), Some("20")),
            ("USD", "1500000", Some("-300000"), Some("-20")),
            ("USD", "0", Some("1200000"), None),
            ("EUR", "1000000", None, None),
        ] {
            let mut values = Values::default();
            values.put(PresentValueBenefit, Some(pv("USD", "1200000")));
            values.put(PresentValueSpending, Some(pv(currency, spending)));
            add_investment_returns(&mut values);
            assert_eq!(
                values
.money(NetPresentValue)
.map(|money| money.amount.as_str()),
                expected_npv
);
            assert_eq!(values.exact(ReturnOnInvestment), expected_roi);
        }
        let mut incomplete = Values::default();
        incomplete.put(PresentValueBenefit, Some(pv("USD", "1200000")));
        add_investment_returns(&mut incomplete);
        assert!(incomplete.get(NetPresentValue).is_none());
        assert!(incomplete.get(ReturnOnInvestment).is_none());
    }

    #[test]
    fn currency_precision_and_standard_week_use_the_owning_records() {
        let mut dictionary = Dictionary::default();
        dictionary.currencies[0].appearance.decimal_places = 3;
        let currency = currency_rows(&dictionary, BaselineSlot::Project);
        let field = super::super::field_by_id("dd10.decimal_digits").unwrap();
        assert!(matches!(currency[0].cell(field), Some(Cell::Integer(3))));

        let mut calendar = crate::new_document("DD10", "Calendar", "2025-01-06 08:00")
.unwrap()
.input
.calendar;
        calendar
.weekday_intervals
.insert(1, vec![["20:30".into(), "24:00".into()]]);
        let mut rows = Vec::new();
        calendar_rows(&mut rows, &calendar, BaselineSlot::Project);
        let field = super::super::field_by_id("dd10.standard_work_week_day_hours").unwrap();
        assert!(matches!(rows[0].cell(field), Some(Cell::Exact(value)) if value == "3.5"));
        assert!(matches!(rows[6].cell(field), Some(Cell::Exact(value)) if value == "0"));
    }
}
