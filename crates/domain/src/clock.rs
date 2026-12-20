//! The clock, the same on every platform. A browser build (wasm32) has no `std::time::SystemTime::now` or
//! `Instant::now` (both panic there); `web-time` reads the page's clock instead. Native builds use the standard types
//! unchanged.

/// A point on the monotonic clock: The standard `Instant` natively, the browser's timer on wasm32.
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

/// `std::time::SystemTime::now`, readable in the browser too. The value is a standard `SystemTime`, so it converts
/// to a chrono date the same way on every platform.
pub fn system_time_now() -> std::time::SystemTime {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap_or_default();
        std::time::UNIX_EPOCH + since
    }
}
