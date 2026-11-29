use sam_commands::{Command, Session, new_document, on_command_stack};

#[test]
fn desktop_and_server_sized_callers_execute_on_the_explicit_stack() {
    std::thread::Builder::new().stack_size(512 * 1024).spawn(|| {
        let mut s=Session::new(new_document("STACK", "Stack", "2025-01-06 08:00").unwrap()).unwrap();
        s.execute(Command::UpsertTypedActivity {previous_id:None,id:"A".into(),name:"A".into(),wbs:"ROOT".into(),
            activity_type:"task_dependent".into(),duration_hours:8}).unwrap();
        s.schedule().unwrap();
        assert!(s.state().calculation.is_some());
    }).unwrap().join().unwrap();
}

#[test]
fn nested_dispatch_reuses_one_command_thread_and_preserves_errors() {
    on_command_stack(|| {
        let id=std::thread::current().id();
        on_command_stack(|| {assert_eq!(std::thread::current().id(),id);Ok(())})?;
        assert_eq!(on_command_stack::<()>(|| Err("refused".into())).unwrap_err(),"refused");
        Ok(())
    }).unwrap();
}
