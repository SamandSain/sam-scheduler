//! EXCHANGE-001 part 3: XER inside a ZIP archive. Written, not run; tested at the end of the whole build.
use sam_exchange::xer_zip::{is_zip, pack, unpack, unpack_if_zip, MAX_ENTRIES};
use std::io::{Cursor, Write};

const XER: &[u8] = b"ERMHDR\t22.12\t2026-11-07\tProject\tadmin\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n%E\n";

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_plain_xer_passes_through_unchanged() {
    assert!(!is_zip(XER));
    assert_eq!(unpack_if_zip(XER.to_vec()).unwrap(), XER);
}

#[test]
fn pack_then_unpack_returns_the_exact_xer_bytes() {
    let zipped = pack("Plan.XER", XER).unwrap();
    assert!(is_zip(&zipped));
    assert_eq!(pack("Plan.XER", XER).unwrap(), zipped, "packing is deterministic");
    let (name, bytes) = unpack(&zipped).unwrap();
    assert_eq!((name.as_str(), bytes.as_slice()), ("Plan.XER", XER));
    assert_eq!(unpack_if_zip(zipped).unwrap(), XER);
}

#[test]
fn other_files_beside_one_xer_are_ignored() {
    let zipped = archive(&[("readme.txt", b"notes"), ("plan.xer", XER)]);
    assert_eq!(unpack(&zipped).unwrap().1, XER);
}

#[test]
fn no_xer_or_several_xers_are_refused_with_names() {
    let none = unpack(&archive(&[("readme.txt", b"notes")])).unwrap_err();
    assert!(none.contains("no .xer") && none.contains("readme.txt"), "{none}");
    let two = unpack(&archive(&[("a.xer", XER), ("b.xer", XER)])).unwrap_err();
    assert!(two.contains("2 .xer files") && two.contains("a.xer") && two.contains("b.xer"), "{two}");
}

#[test]
fn a_folder_entry_is_refused() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.add_directory("sub/", zip::write::SimpleFileOptions::default()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert!(unpack(&bytes).unwrap_err().contains("folder"));
}

#[test]
fn an_entry_over_the_semantic_limit_is_refused_by_what_it_unpacks_to() {
    let big = vec![b'x'; sam_exchange::project_import::MAX_SOURCE_BYTES + 1];
    let error = unpack(&archive(&[("big.xer", &big)])).unwrap_err();
    assert!(error.contains(&format!("{} MiB", sam_exchange::project_import::MAX_SOURCE_MIB)), "{error}");
}

#[test]
fn too_many_entries_and_corrupt_archives_are_refused() {
    let names: Vec<String> = (0..=MAX_ENTRIES).map(|i| format!("f{i}.txt")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    assert!(unpack(&archive(&entries)).unwrap_err().contains("more than"));
    let mut zipped = pack("p.xer", XER).unwrap();
    zipped.truncate(zipped.len() / 2);
    assert!(unpack(&zipped).is_err());
}

#[test]
fn pack_refuses_a_path_or_a_non_xer_name() {
    for name in ["", "dir/p.xer", "p.txt", "..\\p.xer"] {
        assert!(pack(name, XER).is_err(), "{name}");
    }
}
