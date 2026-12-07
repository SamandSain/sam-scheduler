//! Frame-time sections for the large-schedule benchmark (r23-speed). In a test build `span("name")` adds the time until it
//! is dropped to a per-thread table that the benchmark prints; in every other build it is nothing at all.
#[cfg(test)]
mod on {
    use std::{cell::RefCell, collections::BTreeMap, time::Instant};
    thread_local! { static TABLE: RefCell<BTreeMap<&'static str, (f64, u64)>> = const { RefCell::new(BTreeMap::new()) }; }
    pub struct Span(&'static str, Instant);
    pub fn span(name: &'static str) -> Span { Span(name, Instant::now()) }
    impl Drop for Span {
        fn drop(&mut self) {
            let ms = self.1.elapsed().as_secs_f64() * 1000.;
            TABLE.with(|t| { let mut t = t.borrow_mut(); let e = t.entry(self.0).or_default(); e.0 += ms; e.1 += 1; });
        }
    }
    /// The sections since the last call: (name, total ms, times entered), longest first.
    pub fn take() -> Vec<(&'static str, f64, u64)> {
        let mut v: Vec<_> = TABLE.with(|t| std::mem::take(&mut *t.borrow_mut())).into_iter().map(|(k, (ms, n))| (k, ms, n)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }
}
#[cfg(test)]
pub use on::{span, take};
#[cfg(not(test))]
pub struct Span;
#[cfg(not(test))]
#[inline(always)]
pub fn span(_name: &'static str) -> Span { Span }
