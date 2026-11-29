//! LDAP sign-in rules and the protocol against a fake directory on 127.0.0.1 (no real directory, no database).
use super::*;
use tokio::{io::AsyncWriteExt, net::TcpListener};

fn server(url: &str) -> Server {
    Server {
        url: url.into(), base_dn: "ou=people,dc=example,dc=test".into(), bind_dn: "cn=search,dc=example,dc=test".into(),
        user_attribute: "uid".into(), chase_referrals: false, timeout_seconds: 5, ca_certificate_file: String::new(),
    }
}

#[test]
fn addresses_take_ldap_and_ldaps_with_their_default_ports() {
    assert_eq!(address("ldap://127.0.0.1").unwrap(), Address { host: "127.0.0.1".into(), port: 389, tls: false });
    assert_eq!(address("ldap://localhost:3389/").unwrap(), Address { host: "localhost".into(), port: 3389, tls: false });
    assert_eq!(address("ldap://[::1]:1389").unwrap(), Address { host: "::1".into(), port: 1389, tls: false });
    assert_eq!(address("ldaps://directory.example.test").unwrap(), Address { host: "directory.example.test".into(), port: 636, tls: true });
    assert_eq!(address("LDAPS://dc1:3269").unwrap(), Address { host: "dc1".into(), port: 3269, tls: true });
    assert!(address("http://directory").is_err());
    assert!(address("ldap://host:0").is_err());
    assert!(address("ldap://user@host").is_err());
}

#[test]
fn settings_are_off_by_default_and_checked() {
    assert!(!Settings::default().enabled);
    assert!(Settings::default().validate().is_ok());
    assert!(Settings { enabled: true, servers: vec![] }.validate().is_err(), "on needs a server");
    let mut bad = server("ldap://127.0.0.1");
    bad.user_attribute = "uid)(objectClass=*".into();
    assert!(Settings { enabled: true, servers: vec![bad] }.validate().is_err());
    let mut slow = server("ldap://127.0.0.1");
    slow.timeout_seconds = 0;
    assert!(Settings { enabled: true, servers: vec![slow] }.validate().is_err());
    assert!(Settings { enabled: true, servers: vec![server("ldap://127.0.0.1")] }.validate().is_ok());
    let tls = server("ldaps://directory.example.test");
    assert!(Settings { enabled: true, servers: vec![tls.clone()] }.validate().unwrap_err().contains("CA certificate"));
    let with_ca = Server { ca_certificate_file: "C:/SAM/directory-ca.pem".into(), ..tls };
    assert!(Settings { enabled: true, servers: vec![with_ca] }.validate().is_ok());
}

#[test]
fn an_unreadable_or_empty_ca_file_gives_no_tls_client() {
    let missing = Server { ca_certificate_file: "Z:/no/such/ca.pem".into(), ..server("ldaps://directory.example.test") };
    assert!(tls_connector(&missing).err().unwrap().contains("could not be read"));
    let dir = std::env::temp_dir().join(format!("sam-ldap-ca-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let empty = dir.join("empty.pem");
    std::fs::write(&empty, b"not a certificate").unwrap();
    let blank = Server { ca_certificate_file: empty.display().to_string(), ..server("ldaps://directory.example.test") };
    assert!(tls_connector(&blank).err().unwrap().contains("no certificate"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ber_messages_have_the_rfc_4511_shape() {
    let bind = bind_request(1, "cn=a", "pw");
    // SEQUENCE (18 content bytes) { messageID 1, [APPLICATION 0] BindRequest (13 bytes) { version 3, name "cn=a",
    // simple [0] "pw" } }.
    assert_eq!(bind, [0x30, 0x12, 0x02, 0x01, 0x01, 0x60, 0x0D, 0x02, 0x01, 0x03, 0x04, 0x04, b'c', b'n', b'=', b'a', 0x80, 0x02, b'p', b'w']);
    let long = bind_request(300, &"x".repeat(200), "p");
    let (tag, content, rest) = ber::read(&long).unwrap();
    assert_eq!((tag, rest.len()), (0x30, 0));
    assert_eq!(ber::int(ber::children(content).unwrap()[0].1).unwrap(), 300);
    assert_eq!(ber::int(&[0xFF]).unwrap(), -1);
    let done = ber::sequence(0x30, &[ber::integer(0x02, 7), ber::sequence(0x65, &[ber::integer(0x0A, 0), ber::tlv(0x04, b""), ber::tlv(0x04, b"")])]);
    assert_eq!(parse_reply(&done, 7).unwrap(), Reply::Result { op: 0x65, code: 0 });
    assert!(parse_reply(&done, 8).is_err(), "another message ID");
    assert!(ber::read(&[0x30, 0x05, 0x01]).is_err(), "truncated");
}

/// How the fake directory answers.
#[derive(Clone, Copy)]
struct Directory {
    search_account_ok: bool,
    entries: usize,
}

fn result(id: i64, op: u8, code: i64) -> Vec<u8> {
    ber::sequence(0x30, &[ber::integer(0x02, id), ber::sequence(op, &[ber::integer(0x0A, code), ber::tlv(0x04, b""), ber::tlv(0x04, b"")])])
}

async fn fake_directory(directory: Directory) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ldap://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        loop {
            let Ok(message) = read_message(&mut stream).await else { return };
            let (_, content, _) = ber::read(&message).unwrap();
            let parts = ber::children(content).unwrap();
            let id = ber::int(parts[0].1).unwrap();
            let (op, body) = parts[1];
            let answer = match op {
                0x60 => {
                    let fields = ber::children(body).unwrap();
                    let (name, password) = (fields[1].1, fields[2].1);
                    let ok = if name.starts_with(b"cn=search") { directory.search_account_ok } else { password == b"right" && name == b"uid=ann,ou=people" };
                    result(id, 0x61, if ok { 0 } else { 49 })
                }
                0x63 => {
                    let mut out = Vec::new();
                    for _ in 0..directory.entries {
                        out.extend(ber::sequence(0x30, &[ber::integer(0x02, id), ber::sequence(0x64, &[ber::tlv(0x04, b"uid=ann,ou=people"), ber::sequence(0x30, &[])])]));
                    }
                    out.extend(result(id, 0x65, if directory.entries > 1 { 4 } else { 0 }));
                    out
                }
                _ => return,
            };
            if stream.write_all(&answer).await.is_err() {
                return;
            }
        }
    });
    url
}

#[tokio::test]
async fn the_right_password_binds_as_the_one_entry_found() {
    let url = fake_directory(Directory { search_account_ok: true, entries: 1 }).await;
    assert_eq!(authenticate(&server(&url), Some("search-secret"), "ann", "right").await, Ok(()));
}

#[tokio::test]
async fn a_wrong_password_or_an_ambiguous_user_is_refused_without_trying_another_server() {
    let url = fake_directory(Directory { search_account_ok: true, entries: 1 }).await;
    assert_eq!(authenticate(&server(&url), Some("search-secret"), "ann", "wrong").await, Err(Denied::Credentials));
    let url = fake_directory(Directory { search_account_ok: true, entries: 2 }).await;
    assert_eq!(authenticate(&server(&url), Some("search-secret"), "ann", "right").await, Err(Denied::Credentials));
    let url = fake_directory(Directory { search_account_ok: true, entries: 0 }).await;
    assert_eq!(authenticate(&server(&url), Some("search-secret"), "ann", "right").await, Err(Denied::Credentials));
}

#[tokio::test]
async fn a_refused_search_account_or_no_password_moves_on_and_an_empty_password_is_never_sent() {
    let url = fake_directory(Directory { search_account_ok: false, entries: 1 }).await;
    assert!(matches!(authenticate(&server(&url), Some("bad"), "ann", "right").await, Err(Denied::Unavailable(_))));
    assert!(matches!(authenticate(&server(&url), None, "ann", "right").await, Err(Denied::Unavailable(_))));
    assert_eq!(authenticate(&server("ldap://127.0.0.1:9"), Some("x"), "ann", "").await, Err(Denied::Credentials));
    // ldaps:// to a server that speaks plain LDAP fails the TLS handshake: nothing is sent in clear.
    let plain = fake_directory(Directory { search_account_ok: true, entries: 1 }).await;
    let ca = std::env::temp_dir().join(format!("sam-ldap-ca-missing-{}.pem", std::process::id()));
    let tls = Server { ca_certificate_file: ca.display().to_string(), ..server(&plain.replacen("ldap://", "ldaps://", 1)) };
    assert!(matches!(authenticate(&tls, Some("x"), "ann", "right").await, Err(Denied::Unavailable(_))));
}
