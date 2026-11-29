//! File > Import > Resource Only / Role Only: the reviewed plan of a dictionary-only XER, round-tripping
//! the export of `project_export::export_dictionary`.
use sam_commands::dictionary_plan::{plan, Status, Which};
use sam_exchange::project_export::{export_dictionary, Dictionary};

fn project() -> sam_domain::workspace::ProjectDocument {
    let mut d = sam_commands::new_document("DICT", "Dictionary", "2119-09-04 08:00").unwrap();
    d.resource_directory = vec![serde_json::from_value(serde_json::json!({"id":"EL1","name":"Electrician","resource_type":"labor"})).unwrap()];
    d.resource_details = vec![serde_json::json!({"kind":"sam_resource_role_v1","id":"FORE","name":"Foreman"})];
    d
}

#[test]
fn an_exported_resource_file_plans_as_new_in_an_empty_project_and_unchanged_in_its_own() {
    let bytes = export_dictionary(&project(), "2026-11-23", "CAD", Dictionary::Resources).unwrap().bytes;
    let empty = sam_commands::new_document("EMPTY", "Empty", "2119-09-04 08:00").unwrap();
    let fresh = plan(&empty, &bytes, Which::Resources).unwrap();
    assert_eq!((fresh.count(Status::New), fresh.count(Status::Changed), fresh.count(Status::Unchanged)), (1, 0, 0));
    assert_eq!(fresh.commands.len(), 1);
    let same = plan(&project(), &bytes, Which::Resources).unwrap();
    assert_eq!((same.count(Status::New), same.count(Status::Unchanged)), (0, 1));
    assert!(same.commands.is_empty());
    let mut renamed = project();
    renamed.resource_directory[0].name = "Electrician II".into();
    let changed = plan(&renamed, &bytes, Which::Resources).unwrap();
    assert_eq!(changed.count(Status::Changed), 1);
    assert_eq!(changed.commands.len(), 1);
}

#[test]
fn an_exported_role_file_plans_the_same_way() {
    let bytes = export_dictionary(&project(), "2026-11-23", "CAD", Dictionary::Roles).unwrap().bytes;
    let empty = sam_commands::new_document("EMPTY", "Empty", "2119-09-04 08:00").unwrap();
    assert_eq!(plan(&empty, &bytes, Which::Roles).unwrap().count(Status::New), 1);
    assert_eq!(plan(&project(), &bytes, Which::Roles).unwrap().count(Status::Unchanged), 1);
    // A role file holds no resources, and a resource file no roles of its own to choose by mistake.
    assert!(plan(&empty, &bytes, Which::Resources).is_err());
}

#[test]
fn a_project_file_is_refused_with_the_way_to_import_it() {
    let doc = project();
    let project_file = sam_exchange::project_export::export(&doc, "2026-11-23", "CAD");
    if let Ok(export) = project_file {
        let error = plan(&doc, &export.bytes, Which::Resources).err().expect("a project file is not a dictionary");
        assert!(error.contains("holds a project"), "{error}");
    }
}
