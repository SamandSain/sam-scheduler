use super::super::catalog::{Selection, field};
use super::super::{Field, Metric::*, Rule::Current as now, Subject, Subject::*, Unit};

const ACTIVITY: &[Subject] = &[Activity];
const ASSIGNMENT: &[Subject] = &[Assignment];
const PROJECT: &[Subject] = &[Project];
const WBS: &[Subject] = &[Wbs];
const PROJECT_WBS: &[Subject] = &[Project, Wbs];
const EPS: &[Subject] = &[Eps];
const EPS_PROJECT: &[Subject] = &[Eps, Project];
const EXPENSE: &[Subject] = &[Expense];
const RESOURCE: &[Subject] = &[Resource];
const ROLE: &[Subject] = &[Role];
const FUNDING: &[Subject] = &[Funding];
const RISK: &[Subject] = &[Risk];
const RISK_RESPONSE: &[Subject] = &[RiskResponse];
const ROLE_DEMAND: &[Subject] = &[Assignment];
const STAFFING: &[Subject] = &[Project, Wbs, Activity, Role, Assignment];
const ROLLUP: &[Subject] = &[Activity, Wbs, Project, Eps];
const PERIOD: &[Subject] = &[Assignment, Activity, Wbs, Project];
const BUDGET: &[Subject] = &[Project, Wbs, Eps];
const TOTAL_UNITS: &[Subject] = &[Project, Wbs, Resource, Role];

pub(in crate::baseline_fields) const DD03_FIELDS: [Field; 75] = [
    field!(
        "dd03.actual_expense_cost",
        "Actual Expense Cost",
        ROLLUP,
        Currency,
        Current,
        now(ExpenseActualCost),
        unverified_description
),
    field!(
        "dd03.actual_labor_cost",
        "Actual Labor Cost",
        ROLLUP,
        Currency,
        Current,
        now(LaborActualCost),
        vendor_formula
),
    field!(
        "dd03.actual_labor_units",
        "Actual Labor Units",
        ROLLUP,
        Hours,
        Current,
        now(LaborActualUnits),
        unverified_description
),
    field!(
        "dd03.actual_material_cost",
        "Actual Material Cost",
        ROLLUP,
        Currency,
        Current,
        now(MaterialActualCost),
        unverified_description
),
    field!(
        "dd03.actual_nonlabor_cost",
        "Actual Nonlabor Cost",
        ROLLUP,
        Currency,
        Current,
        now(NonlaborActualCost),
        vendor_formula
),
    field!(
        "dd03.actual_nonlabor_units",
        "Actual Nonlabor Units",
        ROLLUP,
        Hours,
        Current,
        now(NonlaborActualUnits),
        unverified_description
),
    field!(
        "dd03.actual_regular_cost",
        "Actual Regular Cost",
        ASSIGNMENT,
        Currency,
        Current,
        now(ActualRegularCost),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_cost",
        "Actual This Period Cost",
        PERIOD,
        Currency,
        Current,
        now(PeriodCost),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_labor_cost",
        "Actual This Period Labor Cost",
        PERIOD,
        Currency,
        Current,
        now(PeriodLaborCost),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_labor_units",
        "Actual This Period Labor Units",
        PERIOD,
        Hours,
        Current,
        now(PeriodLaborUnits),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_material_cost",
        "Actual This Period Material Cost",
        PERIOD,
        Currency,
        Current,
        now(PeriodMaterialCost),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_nonlabor_cost",
        "Actual This Period Nonlabor Cost",
        PERIOD,
        Currency,
        Current,
        now(PeriodNonlaborCost),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_nonlabor_units",
        "Actual This Period Nonlabor Units",
        PERIOD,
        Hours,
        Current,
        now(PeriodNonlaborUnits),
        vendor_formula
),
    field!(
        "dd03.actual_this_period_units",
        "Actual This Period Units",
        PERIOD,
        AssignmentUnits,
        Current,
        now(PeriodUnits),
        vendor_formula
),
    field!(
        "dd03.actual_total_cost_activities",
        "Actual Total Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(ActualTotalCost),
        vendor_formula
),
    field!(
        "dd03.actual_total_cost_eps",
        "Actual Total Cost (EPS)",
        EPS_PROJECT,
        Currency,
        Current,
        now(ActualTotalCost),
        vendor_formula
),
    field!(
        "dd03.annual_discount_rate",
        "Annual Discount Rate",
        EPS_PROJECT,
        Percent,
        Current,
        now(AnnualDiscountRate),
        unverified_description
),
    field!(
        "dd03.cost_account_ids",
        "Cost Account IDs",
        ACTIVITY,
        Text,
        Current,
        now(ActivityCostAccountIds),
        unverified_description
),
    field!(
        "dd03.cost_impact_threshold",
        "Cost Impact Threshold",
        RISK,
        Text,
        Current,
        now(CostImpactThreshold),
        unverified_description
),
    field!(
        "dd03.default_units_time",
        "Default Units/Time",
        PROJECT,
        UnitsPerHour,
        Current,
        now(DefaultUnitsTime),
        unverified_description
),
    field!(
        "dd03.distributed_current_budget",
        "Distributed Current Budget",
        BUDGET,
        Currency,
        Current,
        now(DistributedCurrentBudget),
        vendor_formula
),
    field!(
        "dd03.expense_item",
        "Expense Item",
        EXPENSE,
        Text,
        Current,
        now(ExpenseItem),
        unverified_description
),
    field!(
        "dd03.fund_share",
        "Fund Share",
        FUNDING,
        Percent,
        Current,
        now(FundShare),
        unverified_description
),
    field!(
        "dd03.labor_units_complete",
        "Labor Units % Complete",
        ROLLUP,
        Percent,
        Current,
        now(LaborUnitsPercent),
        vendor_formula
),
    field!(
        "dd03.max_resource_units_time",
        "Max Resource Units/Time",
        RESOURCE,
        UnitsPerHour,
        Current,
        now(MaxResourceUnitsTime),
        unverified_description
),
    field!(
        "dd03.max_role_units_time",
        "Max Role Units/Time",
        ROLE,
        UnitsPerHour,
        Current,
        now(MaxRoleUnitsTime),
        unverified_description
),
    field!(
        "dd03.nonlabor_units_complete",
        "Nonlabor Units % Complete",
        ROLLUP,
        Percent,
        Current,
        now(NonlaborUnitsPercent),
        vendor_formula
),
    field!(
        "dd03.pend_remaining_units",
        "Pend Remaining Units",
        ASSIGNMENT,
        AssignmentUnits,
        Current,
        now(PendRemainingUnits),
        unverified_description
),
    field!(
        "dd03.planned_expense_cost",
        "Planned Expense Cost",
        ROLLUP,
        Currency,
        Current,
        now(ExpensePlannedCost),
        unverified_description
),
    field!(
        "dd03.planned_material_cost",
        "Planned Material Cost",
        ROLLUP,
        Currency,
        Current,
        now(MaterialPlannedCost),
        unverified_description
),
    field!(
        "dd03.planned_non_labor_cost",
        "Planned Non Labor Cost",
        EPS_PROJECT,
        Currency,
        Current,
        now(NonlaborPlannedCost),
        unverified_description
),
    field!(
        "dd03.planned_non_labor_units",
        "Planned Non Labor Units",
        EPS_PROJECT,
        Hours,
        Current,
        now(NonlaborPlannedUnits),
        unverified_description
),
    field!(
        "dd03.planned_nonlabor_cost",
        "Planned Nonlabor Cost",
        ACTIVITY,
        Currency,
        Current,
        now(NonlaborPlannedCost),
        vendor_formula
),
    field!(
        "dd03.planned_nonlabor_units",
        "Planned Nonlabor Units",
        EPS_PROJECT,
        Hours,
        Current,
        now(NonlaborPlannedUnits),
        unverified_description
),
    field!(
        "dd03.planned_non_labor_units_activity",
        "Planned Non-Labor Units",
        ACTIVITY,
        Hours,
        Current,
        now(NonlaborPlannedUnits),
        unverified_description
),
    field!(
        "dd03.planned_total_cost",
        "Planned Total Cost",
        ROLLUP,
        Currency,
        Current,
        now(PlannedTotalCost),
        unverified_description
),
    field!(
        "dd03.proposed_budget",
        "Proposed Budget",
        PROJECT_WBS,
        Currency,
        Current,
        now(ProposedBudget),
        vendor_formula
),
    field!(
        "dd03.rate_source",
        "Rate Source",
        ASSIGNMENT,
        Text,
        Current,
        now(RateSource),
        unverified_description
),
    field!(
        "dd03.remaining_expense_cost_activities",
        "Remaining Expense Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(ExpenseRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_expense_cost_eps",
        "Remaining Expense Cost (EPS)",
        EPS_PROJECT,
        Currency,
        Current,
        now(ExpenseRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_labor_cost_activities",
        "Remaining Labor Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(LaborRemainingCost),
        vendor_formula
),
    field!(
        "dd03.remaining_labor_cost_eps",
        "Remaining Labor Cost (EPS)",
        EPS_PROJECT,
        Currency,
        Current,
        now(LaborRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_labor_units_activities",
        "Remaining Labor Units (Activities)",
        ACTIVITY,
        Hours,
        Current,
        now(LaborRemainingUnits),
        unverified_description
),
    field!(
        "dd03.remaining_labor_units_eps",
        "Remaining Labor Units (EPS)",
        EPS_PROJECT,
        Hours,
        Current,
        now(LaborRemainingUnits),
        unverified_description
),
    field!(
        "dd03.remaining_material_cost_activities",
        "Remaining Material Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(MaterialRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_material_cost_eps",
        "Remaining Material Cost (EPS)",
        EPS_PROJECT,
        Currency,
        Current,
        now(MaterialRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_nonlabor_cost_activities",
        "Remaining Nonlabor Cost (Activities)",
        ACTIVITY,
        Currency,
        Current,
        now(NonlaborRemainingCost),
        vendor_formula
),
    field!(
        "dd03.remaining_nonlabor_cost_eps",
        "Remaining Nonlabor Cost (EPS)",
        EPS_PROJECT,
        Currency,
        Current,
        now(NonlaborRemainingCost),
        unverified_description
),
    field!(
        "dd03.remaining_nonlabor_units_activities",
        "Remaining Nonlabor Units (Activities)",
        ACTIVITY,
        Hours,
        Current,
        now(NonlaborRemainingUnits),
        unverified_description
),
    field!(
        "dd03.remaining_nonlabor_units_eps",
        "Remaining Nonlabor Units (EPS)",
        EPS_PROJECT,
        Hours,
        Current,
        now(NonlaborRemainingUnits),
        unverified_description
),
    field!(
        "dd03.remaining_total_cost",
        "Remaining Total Cost",
        ROLLUP,
        Currency,
        Current,
        now(RemainingTotalCost),
        unverified_description
),
    field!(
        "dd03.requested_units",
        "Requested Units",
        ROLE_DEMAND,
        Hours,
        Current,
        now(RequestedUnits),
        unverified_description
),
    field!(
        "dd03.requested_units_time",
        "Requested Units/Time",
        ASSIGNMENT,
        UnitsPerHour,
        Current,
        now(RequestedUnitsTime),
        unverified_description
),
    field!(
        "dd03.response_total_cost",
        "Response Total Cost",
        RISK_RESPONSE,
        Currency,
        Current,
        now(ResponseTotalCost),
        unverified_description
),
    field!(
        "dd03.staffed_remaining_cost",
        "Staffed Remaining Cost",
        STAFFING,
        Currency,
        Current,
        now(StaffedRemainingCost),
        unverified_description
),
    field!(
        "dd03.staffed_remaining_units",
        "Staffed Remaining Units",
        STAFFING,
        Hours,
        Current,
        now(StaffedRemainingUnits),
        unverified_description
),
    field!(
        "dd03.staffed_units",
        "Staffed Units",
        STAFFING,
        Hours,
        Current,
        now(StaffedUnits),
        unverified_description
),
    field!(
        "dd03.to_date_cost",
        "To Date: Cost",
        PROJECT_WBS,
        Currency,
        Current,
        now(ToDateCost),
        vendor_formula
),
    field!(
        "dd03.to_date_labor_units",
        "To Date: Labor Units",
        PROJECT_WBS,
        Hours,
        Current,
        now(ToDateLaborUnits),
        vendor_formula
),
    field!(
        "dd03.total_benefit_plan",
        "Total Benefit Plan",
        BUDGET,
        Currency,
        Current,
        now(TotalBenefitPlan),
        vendor_formula
),
    field!(
        "dd03.total_funding",
        "Total Funding",
        EPS_PROJECT,
        Currency,
        Current,
        now(TotalFunding),
        unverified_description
),
    field!(
        "dd03.total_present_value_discounted_benefit_plan",
        "Total Present Value (Discounted): Benefit Plan",
        EPS_PROJECT,
        Currency,
        Current,
        now(PresentValueBenefit),
        vendor_formula
),
    field!(
        "dd03.total_present_value_discounted_spending_plan",
        "Total Present Value (Discounted): Spending Plan",
        EPS_PROJECT,
        Currency,
        Current,
        now(PresentValueSpending),
        unverified_description
),
    field!(
        "dd03.total_requested_units",
        "Total Requested Units",
        STAFFING,
        Hours,
        Current,
        now(TotalRequestedUnits),
        unverified_description
),
    field!(
        "dd03.total_spending_plan",
        "Total Spending Plan",
        BUDGET,
        Currency,
        Current,
        now(TotalSpendingPlan),
        vendor_formula
),
    field!(
        "dd03.total_units",
        "Total Units",
        TOTAL_UNITS,
        AssignmentUnits,
        Current,
        now(TotalUnits),
        unverified_description
),
    field!(
        "dd03.unallocated_budget_eps",
        "Unallocated Budget (EPS)",
        EPS,
        Currency,
        Current,
        now(EpsUnallocatedBudget),
        vendor_formula
),
    field!(
        "dd03.unallocated_budget_wbs",
        "Unallocated Budget (WBS)",
        WBS,
        Currency,
        Current,
        now(WbsUnallocatedBudget),
        unverified_description
),
    field!(
        "dd03.unit_of_measure_expenses",
        "Unit of Measure (Expenses)",
        EXPENSE,
        Text,
        Current,
        now(ExpenseUnit),
        unverified_description
),
    field!(
        "dd03.units_complete_activities",
        "Units % Complete (Activities)",
        ACTIVITY,
        Percent,
        Current,
        now(UnitsPercent),
        vendor_formula
),
    field!(
        "dd03.units_complete_assignments",
        "Units % Complete (Assignments)",
        ASSIGNMENT,
        Percent,
        Current,
        now(AssignmentUnitsPercent),
        vendor_formula
),
    field!(
        "dd03.units_complete_eps",
        "Units % Complete (EPS)",
        EPS_PROJECT,
        Percent,
        Current,
        now(UnitsPercent),
        vendor_formula
),
    field!(
        "dd03.unstaffed_remaining_cost",
        "Unstaffed Remaining Cost",
        STAFFING,
        Currency,
        Current,
        now(UnstaffedRemainingCost),
        unverified_description
),
    field!(
        "dd03.unstaffed_remaining_units",
        "Unstaffed Remaining Units",
        STAFFING,
        Hours,
        Current,
        now(UnstaffedRemainingUnits),
        unverified_description
),
    field!(
        "dd03.unstaffed_units",
        "Unstaffed Units",
        STAFFING,
        Hours,
        Current,
        now(UnstaffedUnits),
        unverified_description
),
];
