//! The rooms themselves, without a database: who hears what.
use super::*;

fn arrival(account: &str, full: bool) -> Arrival {
    Arrival { account: account.into(), name: account.into(), profile: "Editor".into(), access: "view".into(), can_edit: true, full, guest: false, comments: true, link: false, digest: [account.len() as u8; 32], revision: 4 }
}

fn heard(lines: &mut mpsc::Receiver<Arc<str>>) -> Vec<Event> {
    std::iter::from_fn(|| lines.try_recv().ok()).map(|text| serde_json::from_str(&text).unwrap()).collect()
}

fn names(event: &Event) -> Vec<(String, u8)> {
    let Event::Here { people, .. } = event else { panic!("not who is here: {event:?}") };
    people.iter().map(|p| (p.name.clone(), p.colour)).collect()
}

#[test]
fn everybody_hears_who_comes_and_goes_and_each_has_a_colour() {
    let hub = Hub::default();
    let (ann, mut to_ann) = hub.enter("P", arrival("ann", true)).unwrap();
    let (ben, mut to_ben) = hub.enter("P", arrival("benno", true)).unwrap();
    let (_, mut elsewhere) = hub.enter("Q", arrival("cy", true)).unwrap();
    let first = heard(&mut to_ann);
    assert_eq!(first.len(), 2);
    assert_eq!(names(&first[1]), [("ann".into(), 0), ("benno".into(), 1)]);
    assert!(matches!(heard(&mut to_ben)[0], Event::Here { you, revision: 4, .. } if you == ben));
    assert_eq!(heard(&mut elsewhere).len(), 1, "another project hears nothing of it");
    hub.leave("P", ann);
    assert_eq!(names(&heard(&mut to_ben)[0]), [("benno".into(), 1)]);
    let (_, mut to_dee) = hub.enter("P", arrival("dee-dee", true)).unwrap();
    assert_eq!(names(&heard(&mut to_dee)[0]), [("benno".into(), 1), ("dee-dee".into(), 2)], "ann may come back, so a colour nobody had");
    // Ann comes back in the same colour. So does Ben, whose old connection the server has not given up yet.
    let (_, mut to_ann) = hub.enter("P", arrival("ann", true)).unwrap();
    assert_eq!(names(&heard(&mut to_ann)[0]).last(), Some(&("ann".into(), 0)));
    let (again, mut to_ben) = hub.enter("P", arrival("benno", true)).unwrap();
    assert_eq!(names(&heard(&mut to_ben)[0]).last(), Some(&("benno".into(), 1)));
    hub.leave("P", again);
    hub.leave("P", ben);
    assert!(hub.busy());
}

#[test]
fn a_move_reaches_the_others_and_unsaved_typing_only_those_who_may_see_everything() {
    let hub = Hub::default();
    let (ann, mut to_ann) = hub.enter("P", arrival("ann", true)).unwrap();
    let (_, mut to_ben) = hub.enter("P", arrival("benno", true)).unwrap();
    let (_, mut to_vic) = hub.enter("P", arrival("vi", false)).unwrap();
    for lines in [&mut to_ann, &mut to_ben, &mut to_vic] { heard(lines); }
    let place = Place { page: "activities".into(), activity: Some("A2020".into()), column: Some("original_duration".into()), typing: Some("15".into()), day: None };
    assert!(hub.moved("P", &[3; 32], Move { id: ann, place: place.clone() }));
    assert_eq!(heard(&mut to_ann), [], "nobody is told their own move");
    assert_eq!(heard(&mut to_ben), [Event::Moved { id: ann, place: place.clone() }]);
    assert_eq!(heard(&mut to_vic), [Event::Moved { id: ann, place: Place { typing: None, ..place.clone() } }]);
    assert!(hub.moved("P", &[3; 32], Move { id: ann, place: place.clone() }));
    assert_eq!(heard(&mut to_ben), [], "the same place twice is one move");
    assert!(!hub.moved("P", &[9; 32], Move { id: ann, place: place.clone() }), "another sign-in cannot move ann");
    assert!(!hub.moved("Q", &[3; 32], Move { id: ann, place }), "nor can ann move in a project they do not have open");
    let (_, mut to_new) = hub.enter("P", arrival("eleven", false)).unwrap();
    let Event::Here { people, .. } = &heard(&mut to_new)[0] else { panic!() };
    assert_eq!((people[0].place.activity.as_deref(), people[0].place.typing.as_deref()), (Some("A2020"), None), "a newcomer sees where people are");
}

#[test]
fn a_save_is_told_once_and_a_connection_that_cannot_keep_up_is_ended() {
    let hub = Hub::default();
    let (ann, mut to_ann) = hub.enter("P", arrival("ann", true)).unwrap();
    let (_, mut to_ben) = hub.enter("P", arrival("benno", true)).unwrap();
    heard(&mut to_ann);
    heard(&mut to_ben);
    let saved = Change { revision: 5, account: Some("ann".into()), name: Some("ann".into()), app: None };
    for _ in 0..2 { hub.changed("P", saved.clone()); }
    hub.changed("P", Change { revision: 4, ..saved.clone() });
    assert_eq!(heard(&mut to_ann), [Event::Changed(saved.clone())]);
    assert_eq!(heard(&mut to_ben), [Event::Changed(saved)]);
    // Ben's app stops reading while ann goes on.
    for n in 0..=BEHIND as u32 { hub.moved("P", &[3; 32], Move { id: ann, place: Place { activity: Some(format!("A{n}")), ..Default::default() } }); }
    assert_eq!(hub.seats().len(), 1);
}

#[test]
fn a_comment_is_told_to_those_who_may_read_them_and_not_as_news_to_who_wrote_it() {
    let hub = Hub::default();
    let (_, mut to_ann) = hub.enter("P", arrival("ann", true)).unwrap();
    let (_, mut to_ben) = hub.enter("P", arrival("benno", true)).unwrap();
    let (_, mut to_guest) = hub.enter("P", Arrival { guest: true, comments: false, ..arrival("guest", false) }).unwrap();
    for lines in [&mut to_ann, &mut to_ben, &mut to_guest] { heard(lines); }
    hub.talked("P", "A2020", "ann", Some("Ann Lee".into()));
    hub.talked("Q", "A2020", "ann", Some("Ann Lee".into()));
    let talk = Talk { activity: "A2020".into(), name: Some("Ann Lee".into()), you: false };
    assert_eq!(heard(&mut to_ben), [Event::Talked(talk.clone())]);
    assert_eq!(heard(&mut to_ann), [Event::Talked(Talk { you: true, ..talk })]);
    assert_eq!(heard(&mut to_guest), []);
}

#[test]
fn a_full_project_and_a_stopping_server_say_so() {
    let hub = Hub::default();
    let everyone: Vec<_> = (0..MAX_PEOPLE).map(|_| hub.enter("P", arrival("ann", true)).unwrap()).collect();
    assert!(hub.enter("P", arrival("one more", true)).is_err_and(|e| e.to_string().contains("100 people")));
    drop(everyone);
    hub.close();
    assert!(!hub.busy());
    assert!(hub.enter("Q", arrival("ann", true)).is_err());
}
