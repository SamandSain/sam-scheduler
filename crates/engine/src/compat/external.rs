//! Links to other projects: external early start and late finish dates, interproject relationships
//! and closed-peer dates.
use super::*;

/// Closed-peer date bounds, by the local activity they bind.
pub(super) struct Closed {
    pub(super) predecessor_finishes: BTreeMap<usize, Vec<Dt>>,
    pub(super) successor_windows: BTreeMap<usize, Vec<(Dt, Dt)>>,
    pub(super) has_successor: BTreeSet<usize>,
}

/// Refuses external-project dates where the rules have no case for them.
pub(super) fn check_dates(act: &Act<'_>, retained: bool) -> Result<()> {
    // Seen on unfinished tasks (Q16 A1020, A1140, A1160) and, under Retained
    // Logic, on a completed one, whose early and late dates they become
    // (q9 B). Seen on Resource Dependent activities too: the 25.12 corpus exports hold 91 Not Started and 42 In Progress
    // ones. Not seen on Level of Effort or WBS
    // Summary activities, nor on a completed one under Progress Override.
    if (act.external_start.is_some() || act.external_finish.is_some())
        && ((act.status == Status::Completed && !retained)
            || act.kind == Kind::LevelOfEffort || act.kind == Kind::WbsSummary)
    {
        return Err(format!(
            "{}: external-project dates on a Level of Effort or WBS Summary activity, or on a completed one under Progress Override, are not covered by the source rules",
            act.id
));
    }
    Ok(())
}

/// Resolves the two ends of an interproject relationship to (project, activity) keys.
pub(super) fn endpoints<'l>(
    link: &'l InterprojectRelationship,
    project_index: &BTreeMap<&str, usize>,
) -> Result<((usize, &'l str), (usize, &'l str))> {
    let pred = *project_index.get(link.predecessor.project.as_str())
.ok_or_else(|| format!("Open linked project {}", link.predecessor.project))?;
    let succ = *project_index.get(link.successor.project.as_str())
.ok_or_else(|| format!("Open linked project {}", link.successor.project))?;
    if pred == succ {
        return Err("Interproject relationships must connect different projects".into());
    }
    Ok(((pred, link.predecessor.activity.as_str()), (succ, link.successor.activity.as_str())))
}

/// Reads the closed-peer links: one open endpoint each, the peer's early and late dates as bounds.
pub(super) fn closed_links(
    closed_links: &[ClosedProjectLink],
    project_index: &BTreeMap<&str, usize>,
    index: &BTreeMap<(usize, &str), usize>,
    acts: &[Act<'_>],
    s: &ScheduleSettings,
    _retained: bool,
    known: &mut Vec<Dt>,
) -> Result<Closed> {
    let mut closed_predecessor_finishes: BTreeMap<_, Vec<Dt>> = BTreeMap::new();
    let mut closed_successor_windows: BTreeMap<_, Vec<(Dt, Dt)>> = BTreeMap::new();
    let mut has_closed_successor = BTreeSet::new();
    for closed in closed_links {
        let link = &closed.relationship;
        let predecessor = project_index.get(link.predecessor.project.as_str());
        let successor = project_index.get(link.successor.project.as_str());
        let (project, local, outgoing) = match (predecessor, successor) {
            (Some(project), None) => (*project, &link.predecessor, true),
            (None, Some(project)) => (*project, &link.successor, false),
            _ => return Err("A closed relationship requires one open endpoint".into()),
        };
        let i = *index.get(&(project, local.activity.as_str())).ok_or("Missing local closed-link activity")?;
        if !s.ignore_external_relationships {
            let activity = &acts[i];
            let end = external_links::LocalEnd {
                task: activity.kind == Kind::Task,
                not_started: activity.status == Status::NotStarted,
                alap: activity.has(Cstr::AsLateAsPossible).is_some(),
                external_dates: activity.external_start.is_some() || activity.external_finish.is_some(),
            };
            if !external_links::admits(&link.relationship_type, i64::from(link.lag_hours.minutes()), &end) {
                return Err(external_links::CLOSED_PEER_REFUSAL.into());
            }
        }
        if s.ignore_external_relationships != closed.events.is_none() {
            return Err("Closed-peer dates do not agree with Schedule Options".into());
        }
        if outgoing {
            has_closed_successor.insert(i);
        }
        if let Some(events) = &closed.events {
            let early = date(&events.early)?;
            let late = date(&events.late)?;
            known.extend([early, late]);
            if outgoing {
                closed_successor_windows.entry(i).or_default().push((early, late));
            } else {
                closed_predecessor_finishes.entry(i).or_default().push(early);
            }
        }
    }
    Ok(Closed {
        predecessor_finishes: closed_predecessor_finishes,
        successor_windows: closed_successor_windows,
        has_successor: has_closed_successor,
    })
}

/// Forward pass: start bounds from an external early start and from closed-peer finishes.
pub(super) fn forward_start_bounds(m: &Model<'_>, i: usize, bs: &mut Vec<Dt>) {
    let a = &m.acts[i];
    // An external early start holds back an in-progress activity too (Q16 A1020).
    bs.extend(a.external_start);
    if let Some(finishes) = m.closed.predecessor_finishes.get(&i) {
        bs.extend(finishes.iter().copied());
    }
}

/// Backward pass: the peer's late dates cap the late finish.
pub(super) fn backward_closed_windows(m: &Model<'_>, i: usize, bf: &mut Vec<Dt>) {
    if let Some(windows) = m.closed.successor_windows.get(&i) {
        bf.extend(windows.iter().map(|(_, late)| *late));
    }
}

/// Backward pass: an external late finish caps the late finish (Q16 A1020, A1140, A1160).
pub(super) fn backward_late_finish_cap(a: &Act<'_>, bf: &mut Vec<Dt>) {
    bf.extend(a.external_finish);
}

/// Free float: room before each closed peer's early date.
pub(super) fn float_room(m: &Model<'_>, i: usize, cal: &CompatCalendar, pef: i64, room: &mut Vec<i64>) -> Result<()> {
    if let Some(windows) = m.closed.successor_windows.get(&i) {
        for (early, _) in windows {
            room.push(cal.pos(*early)? - pef);
        }
    }
    Ok(())
}
