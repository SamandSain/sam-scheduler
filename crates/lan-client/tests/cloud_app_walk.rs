//! SAM Cloud from end to end with a real copy of the cloud site and of a company's server (tools kept with the evidence, r75
//! lab.sh starts them): the program signs in through the browser, SAM lists the company, a project goes there and comes back, and
//! signing out leaves nothing that works. Ignored: it needs those servers.
#![cfg(not(target_arch = "wasm32"))]
use sam_commands::{Session, import_session_bytes, lan::ProjectRead, new_document};
use sam_lan_client::{Client, cloud_app};
use std::{cell::Cell, sync::atomic::AtomicBool};

#[test]
#[ignore = "needs a cloud site and a company's server"]
fn sign_in_copy_there_and_back_and_sign_out() {
    assert!(cloud_app::known().is_none(), "nothing of the cloud shows before the program was used");
    assert_eq!(cloud_app::places().unwrap_err(), cloud_app::SIGNED_OUT);

    let connecting = cloud_app::Connecting::begin("LAB-1").unwrap();
    let (script, cookie) = (std::env::var("SAM_WALK_BROWSER").unwrap(), std::env::var("LAB_COOKIE").unwrap());
    let browser = std::process::Command::new("node").args([script.as_str(), connecting.url.as_str(), cookie.as_str()]).spawn().unwrap();
    let places = connecting.finish(&AtomicBool::new(false)).unwrap();
    assert!(browser.wait_with_output().unwrap().status.success());
    assert_eq!((places.person.name.as_str(), places.companies.len(), places.companies[0].closed.as_deref()), ("Dana Reid", 1, None));
    assert_eq!(cloud_app::known().as_ref(), Some(&places), "SAM finds the company without asking anybody");
    let address = places.companies[0].address.clone();

    // SAM: the company's list, without a word about a password.
    assert!(cloud_app::catalog(&address).unwrap().projects.is_empty());
    let mut here = Session::new(new_document("RF", "Riverside Footbridge", "2027-01-04 08:00").unwrap()).unwrap();
    here.execute(serde_json::from_value(serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": "A1", "name": "Deck", "wbs": "ROOT", "duration_hours": 16})).unwrap()).unwrap();
    let file = here.export_project_bytes().unwrap();
    let there = cloud_app::with_server(&address, |client| client.bring_in(file.clone(), None, None)).unwrap();
    assert_eq!((there.project_id.as_str(), there.revision), ("RF", 1));
    let status = Cell::new(None);
    let again = cloud_app::with_server(&address, |client| client.bring_in(file.clone(), None, None).inspect_err(|e| status.set(e.status)));
    assert!(status.get() == Some(409) && again.unwrap_err().contains("Choose another ID"));
    let list = cloud_app::catalog(&address).unwrap().projects;
    assert_eq!((list.len(), list[0].name.as_str(), list[0].saved.is_some()), (1, "Riverside Footbridge", true));

    // Its server forgets the session, as after a restore: SAM signs in again by itself.
    Client::sign_out(&address).unwrap();
    let opened = cloud_app::with_server(&address, |client| client.open_visible("RF")).unwrap();
    let ProjectRead::Full(project) = opened.read else { panic!("the whole project") };
    let back = Session::from_persisted_state(project.state, project.revision).unwrap().export_project_bytes().unwrap();
    assert_eq!(import_session_bytes(&back).unwrap().document().input.activities.len(), 1);

    cloud_app::sign_out().unwrap();
    assert!(cloud_app::known().is_none());
    assert_eq!(cloud_app::catalog(&address).map(|_| ()).unwrap_err(), cloud_app::SIGNED_OUT, "neither the site nor the company's server lets this computer in");
    println!("WALK PASSED");
}
