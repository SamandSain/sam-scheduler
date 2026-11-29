//! Project website output (INTERFACE-024): the pages built from the project, escaping, section
//! choices, the options' limits and the new-folder rule. Written for the end-of-build testing.
use sam_commands::{new_document, Session, WebsiteOptions};
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout};
use sam_domain::project_issues::{IssuePriority, IssueStatus, ProjectIssue};
use sam_domain::reports::ReportDefinition;
use serde_json::{json, Value};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn fixture() -> Session {
    let mut d = new_document("WS1", "Tower <Phase 1> & more", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    apply(&mut s, json!({"command":"add_wbs","id":"W1","name":"Civil","parent":"ROOT"}));
    for (id, name, h) in [("A", "Alpha <b>slab</b>", 8), ("B", "Bravo wall", 16)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"W1","duration_hours":h}));
    }
    s.schedule().unwrap();
    let layout = ActivityLayout { columns: vec![C::Id, C::Name], grouping: G::None, ..Default::default() };
    s.save_report_definition("Names", ReportDefinition::new("Name list", layout.clone()), false).unwrap();
    s.save_report_definition("Other", ReportDefinition::new("Other list", layout), false).unwrap();
    s.execute(sam_commands::Command::SaveIssue {
        issue: ProjectIssue {
            id: "I1".into(),
            title: "Crane \"late\"".into(),
            description: "a < b".into(),
            status: IssueStatus::Open,
            owner_resource_id: None,
            priority: IssuePriority::High,
            activity_ids: vec!["A".into()],
            identified_by: None,
            date_identified: None,
            tracking: Default::default(),
        },
        replace: false,
    })
.unwrap();
    s
}
fn file<'a>(w: &'a sam_commands::Website, path: &str) -> &'a str {
    &w.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("no {path}")).html
}

/// UI-07: the WBS and Work Products & Documents pages and the display scheme. The default scheme keeps the
/// original stylesheet; document locations are never published; a bad colour publishes nothing.
#[test]
fn wbs_documents_pages_and_display_scheme() {
    let mut s = fixture();
    apply(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,
        "record":{"kind":"sam_work_product_v1","id":"D1","name":"Pour <plan>","description":"","location":"C:/private/secret.pdf","media_type":"",
            "reference_number":"R-7","details":{"status":"Issued","wbs_ids":["W1"]}}}}));
    let standard = s.build_website(&s.website_default_options()).unwrap();
    let mut o = s.website_default_options();
    o.wbs = true;
    o.documents = true;
    o.display = sam_commands::SiteDisplay::scheme("Forest").unwrap();
    let w = s.build_website(&o).unwrap();
    let paths: Vec<&str> = w.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.ends_with(&["wbs.html", "documents.html"]), "{paths:?}");
    assert!(file(&w, "wbs.html").contains("Civil"));
    let docs = file(&w, "documents.html");
    assert!(docs.contains("Pour &lt;plan&gt;") && docs.contains("R-7") && docs.contains("Issued"));
    assert!(!w.files.iter().any(|f| f.html.contains("secret.pdf")));
    assert!(file(&w, "style.css").contains("#24543a") && !file(&w, "style.css").contains("#1f3b5c"));
    assert!(file(&standard, "style.css").contains("#1f3b5c"));
    o.display.banner = "green".into();
    assert!(s.build_website(&o).is_err());
}

#[test]
fn default_website_has_home_activities_every_report_and_issues() {
    let s = fixture();
    let w = s.build_website(&s.website_default_options()).unwrap();
    let paths: Vec<&str> = w.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["index.html", "style.css", "activities.html", "report-1.html", "report-2.html", "issues.html"]);
    assert!(file(&w, "index.html").contains("href=\"report-2.html\""));
    assert!(file(&w, "activities.html").contains("Bravo wall"));
    assert!(file(&w, "issues.html").contains("High"));
    assert!(w.data_date.starts_with("2116-01-06"));
}

#[test]
fn text_from_the_project_is_escaped_and_pages_carry_no_script() {
    let s = fixture();
    let w = s.build_website(&s.website_default_options()).unwrap();
    let all: String = w.files.iter().filter(|f| f.path.ends_with(".html")).map(|f| f.html.as_str()).collect();
    assert!(all.contains("Alpha &lt;b&gt;slab&lt;/b&gt;"));
    assert!(all.contains("Tower &lt;Phase 1&gt; &amp; more"));
    assert!(all.contains("Crane &quot;late&quot;"));
    assert!(!all.contains("<b>slab"));
    assert!(!all.contains("<script"));
    assert!(!all.contains("http://") && !all.contains("https://"));
}

#[test]
fn sections_and_named_reports_are_chosen() {
    let s = fixture();
    let mut o = WebsiteOptions::new("Site");
    o.activities = false;
    o.issues = false;
    o.reports = Some(vec!["Other".into()]);
    let w = s.build_website(&o).unwrap();
    let paths: Vec<&str> = w.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["index.html", "style.css", "report-1.html"]);
    assert!(file(&w, "report-1.html").contains("Other list"));
    o.reports = Some(vec!["Nope".into()]);
    assert!(s.build_website(&o).unwrap_err().contains("Unknown saved report"));
    o.reports = Some(vec![]);
    assert!(s.build_website(&o).unwrap_err().contains("at least one section"));
}

#[test]
fn title_and_description_limits_refuse() {
    let s = fixture();
    for bad in [" Site", "", &"x".repeat(121), "a\u{7}b"] {
        assert!(s.build_website(&WebsiteOptions::new(bad)).is_err(), "{bad:?}");
    }
    let mut o = WebsiteOptions::new("Site");
    o.description = "y".repeat(501);
    assert!(s.build_website(&o).is_err());
}

#[test]
fn publishing_needs_a_new_or_empty_folder_and_writes_every_file() {
    let s = fixture();
    let dir = std::env::temp_dir().join(format!("sam-website-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let written = s.publish_website(&s.website_default_options(), &dir).unwrap();
    assert_eq!(written.len(), 6);
    for f in &written {
        assert!(dir.join(f).is_file());
    }
    let again = s.publish_website(&s.website_default_options(), &dir).unwrap_err();
    assert!(again.contains("not an empty folder"));
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    s.publish_website(&s.website_default_options(), &dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// UI-07 Graphics tab (gap audit item 12): a chosen saved activity layout is published as its own page with its own
/// columns; an unknown layout, a layout chosen twice and an activity layout named as a Tracking layout publish
#[test]
fn chosen_saved_layouts_publish_as_their_own_pages() {
    let mut s = fixture();
    let names = ActivityLayout { columns: vec![C::Id, C::Name], grouping: G::None, ..Default::default() };
    s.save_activity_layout("Names only", names, false).unwrap();
    let mut o = s.website_default_options();
    o.layouts = vec!["Names only".into()];
    let w = s.build_website(&o).unwrap();
    assert!(w.pages.iter().any(|(f, l)| f == "layout-1.html" && l == "Names only"), "{:?}", w.pages);
    assert!(file(&w, "layout-1.html").contains("Bravo wall"));
    assert!(file(&w, "index.html").contains("layout-1.html"), "the home page links the layout page");
    assert!(!serde_json::to_string(&s.website_default_options()).unwrap().contains("layouts"), "unused choices are not written");
    for bad in [vec!["Missing".to_owned()], vec!["Names only".to_owned(), "Names only".to_owned()]] {
        let mut o = s.website_default_options();
        o.layouts = bad;
        assert!(s.build_website(&o).is_err());
    }
    let mut o = s.website_default_options();
    o.tracking_layouts = vec!["Names only".into()];
    assert!(s.build_website(&o).is_err(), "an activity layout is not a Tracking layout");
}
