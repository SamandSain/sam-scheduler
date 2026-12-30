//! What reading a project's imported file gave, kept for the projects worked on last.
//!
//! Every change of an imported project asks again for the same reading of the same file. With room for one project only, two
//! people on a server working in two projects, or one person with two projects open, had the whole file read again for each
//! change. A project has at most one entry of a kind, its newest, and the project used last always has its place; older ones
//! stay while the files they came from are small enough together.
use std::sync::{Mutex, MutexGuard, PoisonError, atomic::{AtomicBool, AtomicUsize, Ordering}};

/// How much the files of the projects kept may measure together. What is kept of them takes about five times that. There was a
/// limit of eight projects too: in a class of 300, each in a small schedule of their own, every change read a file again, and
/// they waited nine seconds instead of half a second (measured 30 Dec 2026).
const FILES: usize = 16 * 1024 * 1024;
static ROOM: AtomicUsize = AtomicUsize::new(FILES);
/// The least a project counts, so that very small ones have an end too.
const SMALLEST: usize = 16 * 1024;

/// More room than usual, for a server whose computer has it.
pub fn room(files: usize) { ROOM.store(files.max(FILES), Ordering::Relaxed); }

static ALL: Mutex<Vec<&'static dyn Forget>> = Mutex::new(Vec::new());

/// Lets go of everything kept, to give its memory back. The next change of a project reads its file again.
pub fn forget() {
    let all = ALL.lock().unwrap_or_else(PoisonError::into_inner).clone();
    for kept in all { kept.forget(); }
}

trait Forget: Sync { fn forget(&self); }

struct Entry<V> { project: String, key: String, file: usize, value: V }

pub struct Recent<V> { entries: Mutex<Vec<Entry<V>>>, known: AtomicBool, only_one: bool }

impl<V: Clone + Send + 'static> Recent<V> {
    pub const fn new() -> Self { Self { entries: Mutex::new(Vec::new()), known: AtomicBool::new(false), only_one: false } }

    /// For what is large and only needed until something smaller was made from it: one project.
    pub const fn one() -> Self { Self { entries: Mutex::new(Vec::new()), known: AtomicBool::new(false), only_one: true } }

    fn entries(&self) -> MutexGuard<'_, Vec<Entry<V>>> { self.entries.lock().unwrap_or_else(PoisonError::into_inner) }

    /// What was kept for `project` under exactly this `key`, which names everything the value was made from.
    pub fn get(&self, project: &str, key: &str) -> Option<V> {
        let mut entries = self.entries();
        let at = entries.iter().position(|entry| entry.project == project && entry.key == key)?;
        entries[..=at].rotate_right(1);
        Some(entries[0].value.clone())
    }

    /// `file`: how many bytes the file has that the value was made from.
    pub fn put(&'static self, project: &str, key: String, file: usize, value: V) {
        if !self.known.swap(true, Ordering::Relaxed) { ALL.lock().unwrap_or_else(PoisonError::into_inner).push(self); }
        let mut entries = self.entries();
        entries.retain(|entry| entry.project != project);
        entries.insert(0, Entry { project: project.to_owned(), key, file, value });
        let (mut files, room) = (0, ROOM.load(Ordering::Relaxed));
        let fits = entries.iter().take(if self.only_one { 1 } else { usize::MAX }).take_while(|entry| { files += entry.file.max(SMALLEST); files <= room }).count();
        entries.truncate(fits.max(1));
    }
}

impl<V: Clone + Send + 'static> Default for Recent<V> { fn default() -> Self { Self::new() } }

impl<V: Clone + Send + 'static> Forget for Recent<V> {
    fn forget(&self) { *self.entries() = Vec::new(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test, because `forget` is for the whole program.
    #[test]
    fn each_project_keeps_its_newest_and_the_ones_used_last_stay() {
        static KEPT: Recent<u8> = Recent::new();
        static LARGE: Recent<u8> = Recent::one();
        let half = FILES / 2;
        let put = |project: &str, key: &str, value| { KEPT.put(project, key.into(), half, value); LARGE.put(project, key.into(), half, value); };
        put("Q", "a", 2);
        put("P", "a", 1);
        assert_eq!((KEPT.get("Q", "a"), KEPT.get("P", "a"), KEPT.get("P", "b")), (Some(2), Some(1), None));
        put("P", "b", 3);
        assert_eq!((KEPT.get("P", "a"), KEPT.get("Q", "a"), KEPT.get("P", "b")), (None, Some(2), Some(3)), "the older reading of P is gone, Q's is not");
        put("R", "a", 4);
        assert_eq!((KEPT.get("Q", "a"), KEPT.get("P", "b"), KEPT.get("R", "a")), (None, Some(3), Some(4)), "Q was used longest ago");
        assert_eq!((LARGE.get("P", "b"), LARGE.get("R", "a")), (None, Some(4)));
        KEPT.put("HUGE", "a".into(), 3 * FILES, 5);
        assert_eq!((KEPT.get("HUGE", "a"), KEPT.get("R", "a")), (Some(5), None), "the project used last is kept whatever its size");
        forget();
        assert_eq!((KEPT.get("HUGE", "a"), LARGE.get("R", "a")), (None, None));
        let most = FILES / SMALLEST;
        for n in 0..=most { KEPT.put(&n.to_string(), "a".into(), 1, 0); }
        assert_eq!((KEPT.get("0", "a"), KEPT.get("1", "a")), (None, Some(0)), "very small ones count too");
        room(2 * FILES);
        for n in 0..=most { KEPT.put(&n.to_string(), "a".into(), 1, 0); }
        assert_eq!((KEPT.get("0", "a"), KEPT.get("1", "a")), (Some(0), Some(0)), "a server with more room keeps them");
    }
}
