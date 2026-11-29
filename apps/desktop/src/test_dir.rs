use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Unique test output, removed even when a test panics.
#[derive(Debug)]
pub struct TestDir(PathBuf);
impl TestDir {
    pub fn new() -> Self {
        loop {
            let path = std::env::temp_dir().join(format!("sam-desktop-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create test directory {}: {e}", path.display()),
            }
        }
    }
}
impl std::ops::Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path { &self.0 }
}
impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path { &self.0 }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove test directory {}: {e}", self.0.display());
        }
    }
}
