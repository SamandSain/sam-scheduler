use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};

const NOW: i64 = 1_800_000_000;
const HERE: &str = "https://acme.cloud.samandsain.com";

fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn key(seed: u8) -> Ed25519KeyPair { Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap() }
fn public(seed: u8) -> String { hex(key(seed).public_key().as_ref()) }
fn config_for(keys: &[u8]) -> Config {
    parse_config(Some(keys.iter().map(|k| public(*k)).collect::<Vec<_>>().join(",")), Some(HERE.into()), None).unwrap().unwrap()
}
fn claims(id: &str) -> Value { json!({"iss": "https://cloud.samandsain.com", "aud": HERE, "sub": "planner", "jti": id, "iat": NOW, "exp": NOW + 60}) }
fn sign(seed: u8, claims: &Value) -> String {
    let body = serde_json::to_vec(claims).unwrap();
    let signature = key(seed).sign(&[SIGNED_PREFIX, body.as_slice()].concat());
    format!("sc1.{}.{}", hex(&body), hex(signature.as_ref()))
}
fn refused<T>(result: Result<T, Failure>) -> bool { matches!(result, Err(Failure::CloudPassRefused)) }

#[test]
fn a_pass_is_accepted_only_when_everything_about_it_is_right() {
    let config = config_for(&[1]);
    let good = claims("0123456789abcdef");
    assert_eq!(check(&config, &sign(1, &good), NOW).unwrap().sub, "planner");
    assert!(check(&config, &sign(1, &good), NOW + 59).is_ok());
    for (name, value) in [
        ("aud", json!("https://other.cloud.samandsain.com")), ("iss", json!("https://cloud.example.com")), ("sub", json!("")), ("sub", json!(" planner")),
        ("jti", json!("short")), ("jti", json!("0123456789abcde/")), ("exp", json!(NOW)), ("exp", json!(NOW + MAX_LIFE + 1)), ("iat", json!(NOW + CLOCK_SKEW + 1)),
    ] {
        let mut wrong = good.clone();
        wrong[name] = value;
        assert!(refused(check(&config, &sign(1, &wrong), NOW)), "{name} {}", wrong[name]);
    }
    let mut extra = good.clone();
    extra["admin"] = json!(true);
    assert!(refused(check(&config, &sign(1, &extra), NOW)), "a pass cannot claim rights");
    assert!(refused(check(&config, &sign(1, &good), NOW + 60)), "expired");
    assert!(refused(check(&config, &sign(2, &good), NOW)), "another key");
}

/// Made by the cloud site's own code (samandsain-cloud, portal/src/lib/cloud-pass.ts, the example its tests describe), so the
/// two sides are known to agree byte for byte.
#[test]
fn the_cloud_sites_own_example_is_accepted() {
    let keys = "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c";
    let pass = "sc1.7b22697373223a2268747470733a2f2f636c6f75642e73616d616e647361696e2e636f6d222c22617564223a2268747470733a2f2f61636d652e636c6f75642e73616d616e647361696e2e636f6d222c22737562223a22706c616e6e6572222c226a7469223a2230313233343536373839616263646566222c22696174223a313830303030303030302c22657870223a313830303030303036307d.6152bf48d2ddeb09cb488132584ed2a8c02f8f644a58ebd5515a28105260f66253a79b8bea959e744fe26c3ce39a53eee824f8c1e85da0915052759fdd2d0505";
    let config = parse_config(Some(keys.into()), Some(HERE.into()), None).unwrap().unwrap();
    assert_eq!(keys, public(1));
    assert_eq!(check(&config, pass, NOW).unwrap().sub, "planner");
    assert!(refused(check(&config, pass, NOW + 60)));
    // Somebody outside the team (portal/tests/shared-projects.test.ts).
    let guest = "sc1.7b22697373223a2268747470733a2f2f636c6f75642e73616d616e647361696e2e636f6d222c22617564223a2268747470733a2f2f61636d652e636c6f75642e73616d616e647361696e2e636f6d222c22737562223a2264616e61406578616d706c652e636f6d222c226a7469223a2230313233343536373839616263646566222c22696174223a313830303030303030302c22657870223a313830303030303036302c226e616d65223a2244616e612052656964222c22656d61696c223a2264616e61406578616d706c652e636f6d222c226775657374223a747275652c226d61795f65646974223a747275657d.8cbaa577308f88a6995d8cdb998b2c6cde94131a18e6555fff8c0f202561463ed785facb3e49cf5846f8d92ff4dd92ddd479bc7cd518b79d4b9f8ca6e56dd102";
    let claims = check(&config, guest, NOW).unwrap();
    assert_eq!((claims.sub.as_str(), claims.email.as_deref(), claims.name.as_deref(), claims.guest, claims.may_edit), ("dana@example.com", Some("dana@example.com"), Some("Dana Reid"), true, true));
}

#[test]
fn a_pass_about_a_guest_names_no_account_and_a_members_claims_no_right() {
    let config = config_for(&[1]);
    let with = |more: Value| { let mut c = claims("0123456789abcdef"); for (key, value) in more.as_object().unwrap() { c[key] = value.clone(); } check(&config, &sign(1, &c), NOW) };
    assert!(with(json!({"name": "Ann Planner", "email": "ann@example.com"})).is_ok());
    assert!(refused(with(json!({"may_edit": true}))), "only a guest's pass speaks of editing");
    assert!(refused(with(json!({"guest": true}))), "a guest is known by their address");
    assert!(refused(with(json!({"guest": true, "email": "dana@example.com"}))), "and not by an account of the team");
    assert!(refused(with(json!({"email": "not an address"}))));
    assert!(refused(with(json!({"email": "ann@example.com", "name": "a\nb"}))));
}

#[test]
fn a_changed_pass_is_refused() {
    let config = config_for(&[1]);
    let pass = sign(1, &claims("0123456789abcdef"));
    let parts: Vec<&str> = pass.split('.').collect();
    let mut body = unhex(parts[1]).unwrap();
    let at = body.windows(7).position(|w| w == b"planner").unwrap();
    body[at..at + 7].copy_from_slice(b"admin00");
    let long = "a".repeat(MAX_PASS_BYTES + 1);
    // The claims signed without the fixed prefix, as a signature made for some other use would be.
    let bare = format!("sc1.{}.{}", parts[1], hex(key(1).sign(&unhex(parts[1]).unwrap()).as_ref()));
    for wrong in [format!("sc1.{}.{}", hex(&body), parts[2]), format!("sc2.{}.{}", parts[1], parts[2]), format!("{pass}.00"), pass.to_uppercase(), bare,
        format!("sc1.{}.", parts[1]), format!("sc1.{}.{}", parts[1], "00".repeat(64)), String::new(), "sc1".into(), long] {
        assert!(refused(check(&config, &wrong, NOW)), "{}", &wrong[..wrong.len().min(60)]);
    }
}

#[test]
fn two_keys_let_the_site_change_its_key() {
    let both = config_for(&[1, 2]);
    for seed in [1, 2] { assert!(check(&both, &sign(seed, &claims("0123456789abcdef")), NOW).is_ok()); }
    assert!(refused(check(&both, &sign(3, &claims("0123456789abcdef")), NOW)));
}

#[test]
fn the_settings_are_checked_in_plain_words() {
    let address = || Some(HERE.to_string());
    assert!(parse_config(None, None, None).unwrap().is_none(), "off without a key");
    assert!(parse_config(Some("  ".into()), address(), None).unwrap().is_none());
    assert_eq!(parse_config(Some(public(1)), Some(format!("{HERE}/")), None).unwrap().unwrap().address, HERE);
    assert!(parse_config(Some(public(1)), None, None).unwrap_err().contains("SAM_CLOUD_SIGNIN_ADDRESS"));
    assert!(parse_config(Some(public(1)), Some("http://acme.cloud.samandsain.com".into()), None).is_err());
    assert!(parse_config(Some(public(1)), address(), Some("ftp://x".into())).unwrap_err().contains("SAM_CLOUD_SIGNIN_SITE"));
    for keys in ["abc".to_string(), public(1).to_uppercase(), [public(1), public(2), public(3)].join(",")] {
        assert!(parse_config(Some(keys), address(), None).unwrap_err().contains("SAM_CLOUD_SIGNIN_KEYS"));
    }
}

#[tokio::test]
async fn a_pass_signs_in_once_and_only_a_live_account() {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else { return };
    let root = Store::connect(&url).unwrap();
    let schema = format!("cloud_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    root.pool().get().await.unwrap().batch_execute(&format!("CREATE SCHEMA {schema}")).await.unwrap();
    let mut connection: tokio_postgres::Config = url.parse().unwrap();
    connection.options(&format!("-c search_path={schema}"));
    let store = Store::connect_config(connection).unwrap();
    store.migrate().await.unwrap();
    store.provision_account("planner", crate::store::token_digest(&"a3".repeat(32)).unwrap()).await.unwrap();
    let config = config_for(&[1]);
    let client = store.pool().get().await.unwrap();

    let pass = sign(1, &claims("aaaaaaaaaaaaaaaa"));
    // A session can be sent but not looked into, so its account is read as the caller would receive it.
    let session = serde_json::to_value(store.cloud_login_at(&config, &pass, None, NOW).await.unwrap()).unwrap();
    assert_eq!(session["account_id"], "planner");
    let held: i64 = client.query_one(
        "SELECT count(*) FROM sam_password_sessions WHERE account_id = 'planner' AND expires_at > statement_timestamp() + interval '11 hours'", &[],
).await.unwrap().get(0);
    assert_eq!(held, 1, "the session is a normal SAM session");
    assert!(refused(store.cloud_login_at(&config, &pass, None, NOW).await), "a pass works once");

    // Two tries with one pass at the same moment: exactly one is let in.
    let twice = sign(1, &claims("bbbbbbbbbbbbbbbb"));
    let (a, b) = tokio::join!(store.cloud_login_at(&config, &twice, None, NOW), store.cloud_login_at(&config, &twice, None, NOW));
    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(), 1);

    // As SAM's window asks, before anybody has an account here. Nothing is set in this process, so the sign-in is off.
    let app = crate::api::router(store.clone());
    for (method, path, body, status, says) in [
        ("GET", "/api/v1/session/methods", "", 200, "\"cloud\":null"),
        ("POST", "/api/v1/session/cloud-login", "{\"pass\":\"sc1.00.00\"}", 400, "Sign in with a SAM password"),
        ("GET", "/api/v1/projects", "", 401, "unauthorized"),
    ] {
        use tower::ServiceExt;
        let request = axum::http::Request::builder().method(method).uri(path).header("content-type", "application/json").body(axum::body::Body::from(body)).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let got = response.status().as_u16();
        let text = String::from_utf8(axum::body::to_bytes(response.into_body(), 64 * 1024).await.unwrap().to_vec()).unwrap();
        assert!((got == status || (status == 400 && got == 422)) && text.contains(says), "{method} {path}: {got} {text}");
    }

    let mut stranger = claims("cccccccccccccccc");
    stranger["sub"] = json!("nobody");
    assert!(refused(store.cloud_login_at(&config, &sign(1, &stranger), None, NOW).await));
    client.execute("UPDATE sam_accounts SET disabled = true WHERE account_id = 'planner'", &[]).await.unwrap();
    assert!(refused(store.cloud_login_at(&config, &sign(1, &claims("dddddddddddddddd")), None, NOW).await), "a switched-off account");
    drop(client);
    root.pool().get().await.unwrap().batch_execute(&format!("DROP SCHEMA {schema} CASCADE")).await.unwrap();
}
