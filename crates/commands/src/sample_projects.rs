//! Sample projects for Database Configuration's Load sample data. The standard behaviour loads the standard sample projects
//! into a new standalone database (G-SA page 13); those are the standard data, so SAM ships its own: two small projects
//! made in SAM (native rules, like File > New), with a WBS, activities, milestones and links, ready to schedule.
use crate::{Result, import_workspace_projects, new_document, task, validate};
use sam_domain::{
    schedule::{Hours, Relationship, SignedHours, Wbs},
    workspace::ProjectDocument,
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;

struct Plan {
    id: &'static str,
    name: &'static str,
    start: &'static str,
    wbs: &'static [(&'static str, &'static str)],
    /// (activity ID, WBS ID, name, working hours; 0 is a milestone, `start` marks a start milestone)
    activities: &'static [(&'static str, &'static str, &'static str, i32)],
    /// (predecessor, successor, type, lag hours)
    links: &'static [(&'static str, &'static str, &'static str, i32)],
}

const OFFICE_FIT_OUT: Plan = Plan {
    id: "SAMPLE-FITOUT",
    name: "Sample: Office Fit-Out",
    start: "2027-01-04 08:00",
    wbs: &[("DESIGN", "Design and approvals"), ("BUILD", "Build"), ("HANDOVER", "Handover")],
    activities: &[
        ("A1000", "DESIGN", "Project start", -1),
        ("A1010", "DESIGN", "Survey existing floor", 16),
        ("A1020", "DESIGN", "Layout design", 40),
        ("A1030", "DESIGN", "Client approval of layout", 24),
        ("A1040", "DESIGN", "Building permit", 80),
        ("A1100", "BUILD", "Strip out", 40),
        ("A1110", "BUILD", "Partitions and ceilings", 80),
        ("A1120", "BUILD", "Electrical and data cabling", 64),
        ("A1130", "BUILD", "Heating and ventilation", 56),
        ("A1140", "BUILD", "Floor finishes", 32),
        ("A1150", "BUILD", "Painting", 40),
        ("A1200", "HANDOVER", "Furniture installation", 24),
        ("A1210", "HANDOVER", "Snagging", 16),
        ("A1220", "HANDOVER", "Handover to client", 0),
    ],
    links: &[
        ("A1000", "A1010", "FS", 0),
        ("A1010", "A1020", "FS", 0),
        ("A1020", "A1030", "FS", 0),
        ("A1030", "A1040", "FS", 0),
        ("A1040", "A1100", "FS", 0),
        ("A1100", "A1110", "FS", 0),
        ("A1110", "A1120", "SS", 16),
        ("A1110", "A1130", "SS", 24),
        ("A1120", "A1140", "FS", 0),
        ("A1130", "A1140", "FS", 0),
        ("A1110", "A1150", "FS", 0),
        ("A1140", "A1200", "FS", 0),
        ("A1150", "A1200", "FS", 0),
        ("A1200", "A1210", "FS", 0),
        ("A1210", "A1220", "FS", 0),
    ],
};

const WAREHOUSE_SHELVING: Plan = Plan {
    id: "SAMPLE-SHELVING",
    name: "Sample: Warehouse Shelving Upgrade",
    start: "2027-02-01 08:00",
    wbs: &[("PLAN", "Planning"), ("INSTALL", "Installation")],
    activities: &[
        ("B1000", "PLAN", "Upgrade start", -1),
        ("B1010", "PLAN", "Load survey", 16),
        ("B1020", "PLAN", "Racking order", 24),
        ("B1030", "PLAN", "Racking delivery", 120),
        ("B1100", "INSTALL", "Clear aisles 1 to 4", 24),
        ("B1110", "INSTALL", "Install racking aisles 1 to 4", 48),
        ("B1120", "INSTALL", "Clear aisles 5 to 8", 24),
        ("B1130", "INSTALL", "Install racking aisles 5 to 8", 48),
        ("B1140", "INSTALL", "Load test and sign-off", 8),
        ("B1150", "INSTALL", "Upgrade complete", 0),
    ],
    links: &[
        ("B1000", "B1010", "FS", 0),
        ("B1010", "B1020", "FS", 0),
        ("B1020", "B1030", "FS", 0),
        ("B1000", "B1100", "FS", 40),
        ("B1030", "B1110", "FS", 0),
        ("B1100", "B1110", "FS", 0),
        ("B1110", "B1120", "FS", 0),
        ("B1120", "B1130", "FS", 0),
        ("B1130", "B1140", "FS", 0),
        ("B1140", "B1150", "FS", 0),
    ],
};

fn build(plan: &Plan) -> Result<ProjectDocument> {
    let mut document = new_document(plan.id, plan.name, plan.start)?;
    let calendar = document.input.calendar.id.clone();
    for (id, name) in plan.wbs {
        document.input.wbs.push(Wbs { id: (*id).into(), parent: Some("ROOT".into()) });
        document.wbs_names.insert((*id).into(), (*name).into());
    }
    for (id, wbs, name, hours) in plan.activities {
        let mut activity = task((*id).into(), (*wbs).into(), calendar.clone(), Hours::from_whole(u32::try_from(*hours).unwrap_or(0)));
        match *hours {
            -1 => activity.activity_type = "start_milestone".into(),
            0 => activity.activity_type = "finish_milestone".into(),
            _ => {}
        }
        document.input.activities.push(activity);
        document.activity_names.insert((*id).into(), (*name).into());
    }
    for (predecessor, successor, kind, lag) in plan.links {
        document.input.relationships.push(Relationship {
            predecessor: (*predecessor).into(),
            successor: (*successor).into(),
            relationship_type: (*kind).into(),
            lag_hours: if *lag == 0 { SignedHours::ZERO } else { SignedHours::from_whole((*lag).into()) },
        });
    }
    validate(&document)?;
    Ok(document)
}

/// SAM's sample projects, built fresh each time.
pub fn sample_projects() -> Result<Vec<ProjectDocument>> {
    [&OFFICE_FIT_OUT, &WAREHOUSE_SHELVING].into_iter().map(build).collect()
}

/// Load sample data: save the sample projects into a new standalone database, as File > Import saves projects.
#[cfg(feature = "local-store")]
pub fn load_sample_projects(store: &mut Workspace) -> Result<usize> {
    let documents = sample_projects()?;
    let count = documents.len();
    import_workspace_projects(store, documents)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_valid_native_projects_and_save_into_a_new_database() {
        let documents = sample_projects().unwrap();
        assert_eq!(documents.len(), 2);
        for document in &documents {
            assert!(document.input.activities.iter().all(|a| document.activity_names.contains_key(&a.id)));
            assert!(document.input.relationships.iter().all(|r| {
                document.input.activities.iter().any(|a| a.id == r.predecessor)
                    && document.input.activities.iter().any(|a| a.id == r.successor)
            }));
            crate::Session::new(document.clone()).unwrap();
        }
        let dir = std::env::temp_dir().join(format!("sam-samples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Workspace::create(&dir.join("samples.db")).unwrap();
        assert_eq!(load_sample_projects(&mut store).unwrap(), 2);
        let ids: Vec<String> = store.list().unwrap().into_iter().map(|p| p.id).collect();
        assert!(ids.contains(&"SAMPLE-FITOUT".to_owned()) && ids.contains(&"SAMPLE-SHELVING".to_owned()), "{ids:?}");
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
