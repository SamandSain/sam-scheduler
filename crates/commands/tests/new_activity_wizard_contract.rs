//! ACTIVITIES-017: a wizard-built activity equals the Add Activity dialog's, project defaults show beside
//! explicit choices, and each step refuses what the dialog refuses. Not run until the end testing.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::new_activity_wizard::{Draft, LinkRow, ResourceRow, Source, Step};
use sam_commands::{Command, Session, new_document};
use sam_domain::schedule::{Hours, SignedHours};
use serde_json::{json, Value};

fn session() -> Session {
    let mut d = new_document("WZ", "Wizard", "2069-01-07 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    Session::new(d).unwrap()
}
fn dialog_command(id: &str, name: &str, hours: u32, kind: Option<&str>) -> Command {
    Command::UpsertActivityPrecise {
        previous_id: None,
        id: id.into(),
        name: name.into(),
        wbs: "ROOT".into(),
        duration_hours: Hours::from_whole(hours),
        activity_type: kind.map(str::to_string),
    }
}
fn activity(s: &Session, id: &str) -> Value {
    let doc = s.document();
    let a = doc.input.activities.iter().find(|a| a.id == id).unwrap();
    json!({"activity": serde_json::to_value(a).unwrap(), "name": doc.activity_names[id]})
}

#[test]
fn defaults_only_wizard_equals_the_dialog() {
    let mut wizard = session();
    let mut table = session();
    let mut draft = Draft::start(wizard.document(), "ROOT", "ROOT");
    draft.name = "Slab".into();
    let id = draft.id.clone();
    assert!(!id.is_empty());
    draft.check_step(Step::Review, wizard.document()).unwrap();
    let command = draft.command(wizard.document()).unwrap();
    assert_eq!(serde_json::to_value(&command).unwrap(), serde_json::to_value(dialog_command(&id, "Slab", draft.defaults.duration_hours, None)).unwrap());
    wizard.execute(command).unwrap();
    table.execute(dialog_command(&id, "Slab", draft.defaults.duration_hours, None)).unwrap();
    assert_eq!(activity(&wizard, &id), activity(&table, &id));
}

#[test]
fn explicit_choices_equal_the_dialog_and_are_labelled() {
    let mut wizard = session();
    let mut table = session();
    let mut draft = Draft::start(wizard.document(), "ROOT", "ROOT");
    draft.id = "W-1".into();
    draft.name = "Handover".into();
    draft.activity_type = "finish_milestone".into();
    draft.hours = "0".into();
    draft.check_step(Step::Review, wizard.document()).unwrap();
    let lines = draft.lines(wizard.document());
    let source = |label: &str| lines.iter().find(|l| l.label == label).unwrap().source;
    assert_eq!(source("Activity Type"), Source::Explicit);
    assert_eq!(source("Original Duration"), Source::Explicit);
    assert_eq!(source("Activity ID"), Source::Explicit);
    assert_eq!(source("WBS"), Source::ProjectDefault);
    assert_eq!(source("Duration Type"), Source::ProjectDefault);
    wizard.execute(draft.command(wizard.document()).unwrap()).unwrap();
    table.execute(dialog_command("W-1", "Handover", 0, Some("finish_milestone"))).unwrap();
    assert_eq!(activity(&wizard, "W-1"), activity(&table, "W-1"));
}

#[test]
fn steps_refuse_what_the_dialog_refuses() {
    let mut s = session();
    s.execute(dialog_command("A1", "Taken", 8, None)).unwrap();
    let mut draft = Draft::start(s.document(), "NO-SUCH-WBS", "ROOT");
    assert_eq!(draft.wbs, "ROOT");
    draft.id = "a1".into();
    assert!(draft.check_step(Step::Id, s.document()).unwrap_err().contains("already exists"));
    draft.id = "A2".into();
    draft.hours = "abc".into();
    assert!(draft.check_step(Step::Duration, s.document()).is_err());
    draft.hours = "8".into();
    draft.activity_type = "finish_milestone".into();
    assert!(draft.check_step(Step::Review, s.document()).is_err(), "a milestone needs 0 hours");
    draft.activity_type = "bogus".into();
    assert!(draft.check_step(Step::Type, s.document()).is_err());
    draft.activity_type = "task_dependent".into();
    draft.wbs = "NO-SUCH-WBS".into();
    assert!(draft.check_step(Step::Wbs, s.document()).is_err());
}

#[test]
fn step_order_walks_forward_and_back() {
    // The 25.12 release opens on "Activity Name".
    assert_eq!(Step::Id.previous(), None);
    assert_eq!(Step::Id.label(), "Activity Name");
    assert_eq!(Step::Id.next(), Some(Step::Wbs));
    assert_eq!(Step::Review.next(), None);
    let mut step = Step::Id;
    let mut seen = vec![step];
    while let Some(n) = step.next() {
        step = n;
        seen.push(n);
    }
    assert_eq!(seen, Step::ALL.to_vec());
    // 12, 10, 13, 15, 16, 18; pages 8, 9, 14 and 17 appear on no path).
    let headings: Vec<&str> = Step::ALL.iter().map(|s| s.label()).collect();
    assert_eq!(headings, [
        "Activity Name", "Work Breakdown Structure", "Activity Type", "Duration Type", "Assign Resources",
        "Activity Units and Duration", "Dependent Activities", "Predecessor Activities", "Successor Activities",
        "More Details", "Expenses", "Activity Codes", "Work Products and Documents", "Congratulations",
    ]);
    // The standard page numbers (TPage), the screen inventory's "Edit > Add > page <N>" keys.
    assert_eq!(Step::ALL.map(|s| s.compat_page()), [1, 2, 3, 4, 5, 6, 7, 11, 12, 10, 13, 15, 16, 18]);
    // The standard behaviour opens both questions on No: Next skips the relationships pages and the further details.
    let s = session();
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    assert!(!draft.relationships && !draft.more_details);
    let mut walked = vec![draft.step];
    while let Some(n) = draft.next_step() {
        draft.step = n;
        walked.push(n);
    }
    assert_eq!(walked, [Step::Id, Step::Wbs, Step::Type, Step::DurationType, Step::Resources, Step::Duration, Step::Relationships, Step::MoreDetails, Step::Review]);
    assert_eq!(draft.previous_step(), Some(Step::MoreDetails));
    // The Yes answers open the standard Predecessor / Successor Activities pages and its Expenses, Activity Codes and Work
    // Products and Documents pages.
    draft.relationships = true;
    draft.more_details = true;
    draft.step = Step::Relationships;
    assert_eq!(draft.next_step(), Some(Step::Predecessors));
    draft.step = Step::MoreDetails;
    assert_eq!(draft.next_step(), Some(Step::Expenses));
    assert_eq!(draft.previous_step(), Some(Step::Successors));
    draft.step = Step::WorkProducts;
    assert_eq!(draft.next_step(), Some(Step::Review));
}

#[test]
fn duration_type_units_and_assign_follow_reference_pages() {
    let mut s = session();
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"}));
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    // Page 4: the project's Duration Type until changed; a change rides after the new activity as the dialog's command.
    assert_eq!(draft.duration_type, draft.defaults.duration_type);
    assert!(draft.duration_type_command().is_none());
    let other = draft.duration_type_choices().into_iter().find(|t| *t != draft.defaults.duration_type).unwrap();
    draft.duration_type = other.clone();
    assert!(matches!(draft.duration_type_command(), Some(Command::SetActivityWorkType { ref duration_type, .. }) if *duration_type == other));
    draft.duration_type = "not_a_type".into();
    assert!(draft.check_step(Step::DurationType, s.document()).is_err());
    draft.duration_type = draft.defaults.duration_type.clone();
    // Page 5: Assign adds the standard default units (one an hour over the Original Duration); Remove takes the selected row.
    draft.assign("CREW");
    draft.assign("CREW");
    assert_eq!(draft.resources.len(), 1, "assigned once");
    assert_eq!(draft.resources[0].planned_hours, draft.hours.trim());
    // Page 6: High Labor Units is the one labor assignment's units; no nonlabor resource, so no nonlabor units.
    let doc = s.document().clone();
    draft.units_row(&doc, true).expect("one labor resource").planned_hours = "24".into();
    assert!(draft.units_row(&doc, false).is_none());
    assert!(matches!(draft.network_changes().unwrap().last(), Some(sam_commands::activity_network::Change::AddResourceAssignment { planned_units_hours, .. }) if planned_units_hours == "24"));
    draft.resource_selected = Some(0);
    draft.remove_selected();
    assert!(draft.resources.is_empty());
}

#[test]
fn the_yes_pages_follow_the_new_activity_with_their_own_windows_commands() {
    let s = session();
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    draft.id = "W-EXP".into();
    draft.expenses.push(sam_commands::new_activity_wizard::ExpenseRow { name: "Crane hire".into(), cost: "1250.00".into() });
    // "No, thanks." (the standard default): the expense page's rows are not sent.
    assert!(draft.follow_steps(s.document()).unwrap().is_empty());
    draft.more_details = true;
    let steps = draft.follow_steps(s.document()).unwrap();
    assert_eq!(steps.len(), 1);
    match &steps[0].1 {
        Command::SaveExpense { expense, replace: false } => {
            assert_eq!((expense.activity_id.as_str(), expense.name.as_str(), expense.planned_units.as_deref()), ("W-EXP", "Crane hire", Some("1")));
            assert_eq!(expense.price_per_unit.as_ref().map(|m| (m.currency.as_str(), m.amount.as_str())), Some(("USD", "1250.00")));
        }
        other => panic!("the Expenses window's command, got {other:?}"),
    }
    // The whole wizard still checks, the expense included, on a copy of the project.
    draft.check_step(Step::Review, s.document()).unwrap();
    // An expense needs its item; Delete takes the selected row.
    draft.expenses.push(Default::default());
    assert!(draft.check_step(Step::Expenses, s.document()).is_err());
    draft.step = Step::Expenses;
    draft.row_selected = Some(1);
    draft.remove_row();
    assert_eq!(draft.expenses.len(), 1);
    // Assign on the relationship pages adds each activity once, with the standard default type.
    draft.assign_link(false, "P1");
    draft.assign_link(false, "P1");
    assert_eq!(draft.predecessors.len(), 1);
    assert_eq!(draft.predecessors[0].relationship_type, LinkRow::blank().relationship_type);
}

#[test]
fn extra_pages_send_the_ordinary_dialog_commands_and_equal_a_table_activity() {
    let seed = |s: &mut Session| {
        s.execute(dialog_command("P1", "Before", 8, None)).unwrap();
        s.execute(dialog_command("S1", "After", 8, None)).unwrap();
    };
    let mut wizard = session();
    let mut table = session();
    seed(&mut wizard);
    seed(&mut table);
    let mut draft = Draft::start(wizard.document(), "ROOT", "ROOT");
    draft.id = "W-9".into();
    draft.name = "Linked".into();
    draft.predecessors.push(LinkRow { activity_id: "P1".into(), relationship_type: "SS".into(), lag_hours: "4".into() });
    draft.successors.push(LinkRow { activity_id: "S1".into(), relationship_type: "FS".into(), lag_hours: String::new() });
    // The links count once "Yes, I would like to configure relationships now." is chosen (the standard page 7).
    draft.relationships = true;
    draft.more_details = true;
    for step in [Step::Resources, Step::Predecessors, Step::Successors, Step::Review] {
        draft.check_step(step, wizard.document()).unwrap();
    }
    let commands = draft.commands(wizard.document()).unwrap();
    assert_eq!(commands.len(), 3, "dialog command, one predecessor link, one successor link; calendar untouched sends nothing");
    for c in commands { wizard.execute(c).unwrap(); }
    table.execute(dialog_command("W-9", "Linked", draft.defaults.duration_hours, None)).unwrap();
    table.execute(Command::AddRelationshipPrecise { predecessor: "P1".into(), successor: "W-9".into(), relationship_type: "SS".into(), lag_hours: SignedHours::from_whole(4) }).unwrap();
    table.execute(Command::AddRelationshipPrecise { predecessor: "W-9".into(), successor: "S1".into(), relationship_type: "FS".into(), lag_hours: SignedHours::from_whole(0) }).unwrap();
    assert_eq!(activity(&wizard, "W-9"), activity(&table, "W-9"));
    assert_eq!(serde_json::to_value(&wizard.document().input.relationships).unwrap(), serde_json::to_value(&table.document().input.relationships).unwrap());
}

#[test]
fn extra_pages_refuse_what_the_ordinary_dialogs_refuse() {
    let mut s = session();
    s.execute(dialog_command("P1", "Before", 8, None)).unwrap();
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    draft.calendar = "NOPE".into();
    assert!(draft.check_step(Step::Review, s.document()).is_err(), "an unknown calendar is refused at Finish");
    draft.calendar = s.document().input.calendar.id.clone();
    draft.resources.push(ResourceRow { resource_id: "NOBODY".into(), planned_hours: "8".into() });
    assert!(draft.check_step(Step::Resources, s.document()).is_err());
    draft.resources.clear();
    draft.predecessors.push(LinkRow { activity_id: "P1".into(), relationship_type: "XX".into(), lag_hours: String::new() });
    assert!(draft.check_step(Step::Predecessors, s.document()).is_err(), "unknown relationship type");
    draft.predecessors[0].relationship_type = "FS".into();
    draft.predecessors.push(draft.predecessors[0].clone());
    assert!(draft.check_step(Step::Predecessors, s.document()).is_err(), "same predecessor twice");
    draft.predecessors.pop();
    draft.relationships = true;
    draft.successors.push(LinkRow { activity_id: "P1".into(), relationship_type: "FS".into(), lag_hours: String::new() });
    assert!(draft.check_step(Step::Review, s.document()).is_err(), "one activity cannot be both predecessor and successor");
}

#[test]
fn finish_with_expense_and_duration_type_is_one_reviewed_proposal_and_one_undo_step() {
    // wizard2: Finish stages the activity, its assignments and links AND the later pages' commands (Duration Type,
    // expenses, codes, documents) in one Preview; Confirm applies them as one change, Undo takes them all back.
    let mut s = session();
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    draft.id = "W-ONE".into();
    draft.more_details = true;
    draft.expenses.push(sam_commands::new_activity_wizard::ExpenseRow { name: "Crane hire".into(), cost: "10.00".into() });
    let changes = draft.network_changes().unwrap();
    let steps = draft.follow_steps(s.document()).unwrap();
    assert!(!steps.is_empty());
    let sam_commands::ReviewRoute::Review(preview) = s.review_new_activity(&changes, &steps).unwrap() else { panic!("a preview") };
    s.apply_review_preview(preview).unwrap();
    assert!(s.document().input.activities.iter().any(|a| a.id == "W-ONE"));
    assert!(sam_domain::expenses::recognized_rows(s.document()).unwrap().iter().any(|e| e.activity_id == "W-ONE" && e.name == "Crane hire"));
    assert!(s.undo(), "one Undo step");
    assert!(!s.document().input.activities.iter().any(|a| a.id == "W-ONE"), "the activity and its expense go back together");
    assert!(sam_domain::expenses::recognized_rows(s.document()).unwrap().iter().all(|e| e.activity_id != "W-ONE"));
}

#[test]
fn units_typed_with_no_resource_of_the_kind_are_refused_with_the_way_to_keep_them() {
    // wizard2: The standard page 6 keeps High Labor / Nonlabor Units live with nothing assigned; SAM keeps units on assignments,
    // so a typed value other than 0 is refused on Next in plain words, and 0 (the standard proposal) passes.
    let s = session();
    let mut draft = Draft::start(s.document(), "ROOT", "ROOT");
    assert_eq!((draft.loose_labor_units.as_str(), draft.loose_nonlabor_units.as_str()), ("0", "0"));
    draft.check_step(Step::Duration, s.document()).unwrap();
    draft.loose_labor_units = "16".into();
    let refused = draft.check_step(Step::Duration, s.document()).unwrap_err();
    assert!(refused.contains("High Labor Units") && refused.contains("Assign Resources"), "{refused}");
    draft.loose_labor_units = "0".into();
    draft.loose_nonlabor_units = "8".into();
    assert!(draft.check_step(Step::Duration, s.document()).unwrap_err().contains("High Nonlabor Units"));
    assert!(draft.check_step(Step::Review, s.document()).is_err(), "Finish checks the page too");
}
