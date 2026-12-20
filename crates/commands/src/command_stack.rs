//! A known stack budget for the command dispatchers on every caller/runtime.
use std::cell::Cell;

const COMMAND_STACK_BYTES: usize = 16 * 1024 * 1024;
thread_local! { static COMMAND_STACK: Cell<bool> = const { Cell::new(false) }; }

/// CLI dispatch can exceed Windows' default 1 MiB in unoptimized builds.
/// Session commands also run on desktop and Tokio blocking threads. Keep both
/// on the same explicit budget without depending on a particular PE header.
/// Nested command execution reuses this thread, rather than spawning recursively.
#[inline(never)]
pub fn on_command_stack<T: Send>(work: impl FnOnce() -> Result<T, String> + Send) -> Result<T, String> {
    if COMMAND_STACK.get() { return work(); }
    // The caller's description actor (constraint_descriptions::with_actor) is thread-local; carry it to the worker.
    let actor = crate::constraint_descriptions::actor_override();
    // So is the database an import or export goes into.
    let database = sam_exchange::project_import::current_global_data();
    // The browser cannot start a thread (the page's stack is all there is): the same work runs here, under the same
    // description actor and import database.
    if cfg!(target_arch = "wasm32") {
        COMMAND_STACK.set(true);
        let result = {
            let _database = database.as_ref().map(sam_exchange::project_import::enter_global_data);
            match &actor {
                Some(actor) => crate::constraint_descriptions::with_actor(actor, work),
                None => work(),
            }
        };
        COMMAND_STACK.set(false);
        return result;
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new().name("sam-command".into()).stack_size(COMMAND_STACK_BYTES)
.spawn_scoped(scope, move || {
                COMMAND_STACK.set(true);
                let _database = database.as_ref().map(sam_exchange::project_import::enter_global_data);
                match actor {
                    Some(actor) => crate::constraint_descriptions::with_actor(&actor, work),
                    None => work(),
                }
            }).map_err(|e| format!("Cannot start command worker: {e}"))?
.join().map_err(|_| "Command worker panicked; reopen the project before retrying.".to_string())?
    })
}
