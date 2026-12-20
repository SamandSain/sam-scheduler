//! Answers from async work (a server call) back to the frame loop. The browser runs one thread, so a shared queue is enough.
use std::{cell::RefCell, collections::VecDeque, future::Future, rc::Rc};

pub struct Inbox<T>(Rc<RefCell<VecDeque<T>>>);

impl<T> Clone for Inbox<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: 'static> Inbox<T> {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(VecDeque::new())))
    }

    /// The oldest answer not yet read.
    pub fn take(&self) -> Option<T> {
        self.0.borrow_mut().pop_front()
    }

    /// Runs `work` in the background and queues its answer here; the window is asked to draw again when it arrives.
    pub fn run(&self, ctx: &eframe::egui::Context, work: impl Future<Output = T> + 'static) {
        let (inbox, ctx) = (self.clone(), ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let answer = work.await;
            inbox.0.borrow_mut().push_back(answer);
            ctx.request_repaint();
        });
    }
}
