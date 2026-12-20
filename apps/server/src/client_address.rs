//! The address a request came from, for the sign-in limit and the log.
//!
//! Normally that is the address of the connection. When `SAM_TRUSTED_PROXY=loopback` is set, a web server on this same
//! computer passes the requests on and tells the server the real address in the `X-Forwarded-For` header. The header is
//! believed only when the connection itself comes from this computer, and only its right-most entry is used, because that
//! is the entry the proxy added; anything a client wrote before it is ignored. Without the setting the header is ignored.
use crate::settings;
use axum::{extract::{ConnectInfo, FromRequestParts}, http::request::Parts};
use std::{convert::Infallible, net::{IpAddr, SocketAddr}};

/// The only value SAM_TRUSTED_PROXY accepts.
const LOOPBACK: &str = "loopback";

// Tests turn the setting on for one test only (a task-local value), because the process environment is shared by tests
// that run side by side.
#[cfg(test)]
tokio::task_local! { pub(crate) static TEST_TRUSTED_PROXY: bool; }
#[cfg(test)]
fn test_override() -> Option<bool> { TEST_TRUSTED_PROXY.try_with(|value| *value).ok() }
#[cfg(not(test))]
fn test_override() -> Option<bool> { None }

/// True when SAM_TRUSTED_PROXY=loopback is set.
pub(crate) fn trusts_loopback_proxy() -> bool {
    if let Some(value) = test_override() { return value; }
    settings::var("SAM_TRUSTED_PROXY").is_some_and(|value| value.trim().eq_ignore_ascii_case(LOOPBACK))
}

/// A plain-words problem with SAM_TRUSTED_PROXY, for `sam-server check-settings` and `serve`; `None` when it is fine.
pub(crate) fn settings_problem() -> Option<String> {
    let value = settings::var("SAM_TRUSTED_PROXY")?;
    (!value.trim().eq_ignore_ascii_case(LOOPBACK)).then(|| format!("SAM_TRUSTED_PROXY must be {LOOPBACK} (or not set), not {value:?}."))
}

/// An address with an IPv4 address written as IPv6 (::ffff:a.b.c.d) turned back into IPv4.
fn plain(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(address, IpAddr::V4),
        v4 => v4,
    }
}

/// One X-Forwarded-For entry: an address, optionally with a port, optionally in brackets.
fn parse_entry(entry: &str) -> Option<IpAddr> {
    let entry = entry.trim();
    entry.parse::<IpAddr>().ok()
.or_else(|| entry.parse::<SocketAddr>().ok().map(|socket| socket.ip()))
.or_else(|| entry.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().ok())
.map(plain)
}

/// The client address: the connection's own address, unless `trust_loopback` is true and the connection comes from this
/// computer, in which case it is the right-most entry of the forwarded list (all `forwarded` header values read as one
/// list, in order). A missing or unreadable forwarded list leaves the connection's own address.
pub(crate) fn resolve(peer: Option<SocketAddr>, forwarded: &[&str], trust_loopback: bool) -> Option<IpAddr> {
    let peer = peer.map(|socket| plain(socket.ip()));
    if trust_loopback && peer.is_some_and(|ip| ip.is_loopback()) {
        let rightmost = forwarded.iter().rev().flat_map(|value| value.rsplit(',')).map(str::trim).find(|entry| !entry.is_empty());
        if let Some(address) = rightmost.and_then(parse_entry) { return Some(address); }
    }
    peer
}

/// The client address of the request, as a handler argument. `None` when the connection's address is not known.
pub(crate) struct ClientAddress(pub(crate) Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|info| info.0);
        let forwarded: Vec<&str> = parts.headers.get_all("x-forwarded-for").iter().filter_map(|value| value.to_str().ok()).collect();
        Ok(Self(resolve(peer, &forwarded, trusts_loopback_proxy())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(text: &str) -> Option<SocketAddr> { Some(text.parse().unwrap()) }
    fn ip(text: &str) -> Option<IpAddr> { Some(text.parse().unwrap()) }

    #[test]
    fn forwarded_for_is_ignored_from_a_peer_that_is_not_this_computer() {
        let spoof = ["198.51.100.7"];
        assert_eq!(resolve(peer("203.0.113.9:50000"), &spoof, true), ip("203.0.113.9"));
        assert_eq!(resolve(peer("[2001:db8::5]:50000"), &spoof, true), ip("2001:db8::5"));
    }

    #[test]
    fn forwarded_for_is_ignored_unless_the_setting_is_on() {
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["198.51.100.7"], false), ip("127.0.0.1"));
    }

    #[test]
    fn forwarded_for_loopback_peer_with_the_setting_on_uses_the_right_most_entry() {
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["198.51.100.7"], true), ip("198.51.100.7"));
        // Entries a client wrote itself stand to the left of the one the proxy added.
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["10.9.9.9, 192.0.2.1, 198.51.100.7"], true), ip("198.51.100.7"));
        assert_eq!(resolve(peer("[::1]:50000"), &["10.9.9.9", "198.51.100.7"], true), ip("198.51.100.7"));
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["198.51.100.7:4433"], true), ip("198.51.100.7"));
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["[2001:db8::9]:4433"], true), ip("2001:db8::9"));
        assert_eq!(resolve(peer("[::ffff:127.0.0.1]:50000"), &["198.51.100.7"], true), ip("198.51.100.7"));
    }

    #[test]
    fn forwarded_for_missing_or_unreadable_list_leaves_the_connection_address() {
        assert_eq!(resolve(peer("127.0.0.1:50000"), &[], true), ip("127.0.0.1"));
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["", " , "], true), ip("127.0.0.1"));
        assert_eq!(resolve(peer("127.0.0.1:50000"), &["not an address"], true), ip("127.0.0.1"));
        assert_eq!(resolve(None, &["198.51.100.7"], true), None);
    }
}
