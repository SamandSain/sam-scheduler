//! r19-cli: the command line's help is plain words. `help` is a short overview, `help all` lists every command, and
//! neither carries a developer note or a company name. Run once at the end of the build.
use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(args).output().expect("sam-scheduler starts");
    (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned())
}

const NOT_IN_HELP: [&str; 12] = [
    "The standard behaviour", "The standard", "the database", "unverified", "parity", "compatibility", "not captured", "no full source", "claimed",
    "release 22.12", "The standard behaviour", "The standard behaviour",
];

#[test]
fn help_is_a_short_overview_and_help_all_lists_every_command_in_plain_words() {
    let (code, overview) = run(&["help"]);
    assert_eq!(code, 0);
    assert!(overview.lines().count() < 60, "the overview is short");
    for word in ["workspace create", "workspace import-xer", "workspace schedule", "mcp", "call", "help all", "help --json"] {
        assert!(overview.contains(word), "the overview names {word}");
    }
    assert_eq!(run(&["--help"]).1, overview, "--help is the same overview");
    let (code, all) = run(&["help", "all"]);
    assert_eq!(code, 0);
    assert!(all.lines().count() > 300, "help all lists every command");
    for word in ["workspace export-xer", "workspace export-xml", "export-msp", "workspace prepare-leveling", "sam-scheduler mcp", "sam-scheduler call"] {
        assert!(all.contains(word), "help all names {word}");
    }
    for text in [&overview, &all] {
        for word in NOT_IN_HELP {
            assert!(!text.to_lowercase().contains(&word.to_lowercase()), "the help does not say {word:?}");
        }
    }
}

#[test]
fn help_json_lists_every_operation_with_a_description_and_an_example() {
    let (code, text) = run(&["help", "--json"]);
    assert_eq!(code, 0);
    let help: serde_json::Value = serde_json::from_str(&text).expect("help --json is JSON");
    let operations = help["operations"].as_array().expect("operations");
    assert!(operations.len() > 200);
    for operation in operations {
        let name = operation["name"].as_str().unwrap();
        assert!(operation["summary"].as_str().is_some_and(|s| s.len() > 20), "{name} has a description");
        assert!(operation["input_schema"].is_object() && operation.get("example").is_some(), "{name} has a schema and an example");
    }
}
