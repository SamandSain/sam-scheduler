//! PRIVACY.md describes the desktop and server connections and names the three places that can open a
//! network connection. This test keeps that true: a network library added to any other package of the workspace (in
//! its dependencies, not its test dependencies) fails the build.

use std::path::Path;

/// Libraries that open network connections: HTTP clients and servers, database and mail clients, sockets.
const NETWORK: [&str; 25] = [
    "reqwest", "ureq", "hyper", "isahc", "attohttpc", "curl", "surf", "ehttp", "gloo-net", "reqwasm", "tiberius",
    "tokio-postgres", "postgres", "sqlx", "lettre", "ldap3", "axum", "axum-server", "actix-web", "warp", "tiny_http",
    "tungstenite", "tokio-tungstenite", "rocket", "rumqttc",
];

/// Where PRIVACY.md says connections are made, and with what.
const ALLOWED: [(&str, &[&str]); 3] = [
    ("crates/lan-client", &["reqwest"]),
    ("crates/storage", &["tiberius"]),
    ("apps/server", &["axum", "axum-server", "tokio-postgres", "lettre", "ldap3", "hyper", "reqwest"]),
];

fn dependency_names(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            let table = line.trim_matches(|c| c == '[' || c == ']');
            in_deps = table == "dependencies" || (table.starts_with("target.") && table.ends_with(".dependencies"));
            continue;
        }
        if in_deps && let Some((name, _)) = line.split_once('=') {
            let name = name.trim().trim_matches('"').split('.').next().unwrap_or("").to_owned();
            if !name.is_empty() && !name.starts_with('#') {
                names.push(name);
            }
        }
    }
    names
}

#[test]
fn only_the_packages_privacy_md_names_carry_a_network_library() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let members: Vec<&str> = workspace
.lines()
.find(|l| l.trim_start().starts_with("members"))
.expect("the workspace lists its members on one line")
.split('"')
.skip(1)
.step_by(2)
.collect();
    assert!(members.len() >= 5, "members read: {members:?}");
    let mut found = Vec::new();
    for member in &members {
        let manifest = std::fs::read_to_string(root.join(member).join("Cargo.toml")).unwrap();
        let allowed = ALLOWED.iter().find(|(m, _)| m == member).map(|(_, libs)| *libs).unwrap_or(&[]);
        for name in dependency_names(&manifest) {
            if NETWORK.contains(&name.as_str()) && !allowed.contains(&name.as_str()) {
                found.push(format!("{member}: {name}"));
            }
        }
    }
    assert!(found.is_empty(), "network libraries outside the places PRIVACY.md names: {found:?}");
}

#[test]
fn privacy_names_the_servers_oauth_metadata_fetch() {
    let privacy = include_str!("../../../PRIVACY.md");
    for term in ["apps/server", "reqwest", "OAuth", "client metadata", "return address"] {
        assert!(privacy.contains(term), "Missing from PRIVACY.md: {term}");
    }
}

#[test]
fn the_dependency_reader_sees_plain_dotted_and_target_dependencies() {
    let manifest = "[package]\nname = \"x\"\n[dependencies]\nreqwest = { version = \"1\" }\nlettre.workspace = true\n[dev-dependencies]\naxum = \"1\"\n[target.'cfg(windows)'.dependencies]\ntiberius = \"0.12\"\n";
    assert_eq!(dependency_names(manifest), ["reqwest", "lettre", "tiberius"]);
}
