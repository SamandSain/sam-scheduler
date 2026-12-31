//! `lan import-file`: put a project file (an XER file or a SAM XML file) on a shared server from the command line.
//! It builds the request itself, the way the desktop's shared-server import window does (`begin_shared_compat_import` and
//! `finish_shared_compat_import` in the desktop's app.rs), so nobody writes a REQUEST.json by hand: the file's bytes and
//! encoding, the four local calculation choices (a small CONTEXT.json) and, for each project of the file whose ID the
//! server already holds, one explicit choice: replace the stored project (its stored revision is checked at the save) or
//! add the file's project as a copy under the next free ID. The server's rules are unchanged: a preview that saves
//! nothing and prints one approval code, then a commit that repeats the same command with that code. Administrator only.
use sam_commands::obs_import::{FileRequest, FileSource};
use sam_domain::{file_messages::nothing_saved as before_save, obs::ImportPolicy};
use sam_lan_client::Client;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Default, PartialEq)]
enum Ids {
    #[default]
    Nobody,
    All,
    Listed(BTreeSet<String>),
}

impl Ids {
    fn parse(word: &str, text: &str) -> Result<Self, String> {
        if text == "all" {
            return Ok(Self::All);
        }
        if text.trim().is_empty() {
            return Err(format!("{word}= needs project IDs separated by commas, or all."));
        }
        let mut listed = BTreeSet::new();
        for piece in text.split(',') {
            let id = piece.trim();
            if id.is_empty() {
                return Err(format!("{word}={text} has a comma with no project ID beside it. Give project IDs separated by single commas, or all. Nothing was saved."));
            }
            if !listed.insert(id.to_owned()) {
                return Err(format!("{word}={text} names project {id} more than once. Name each project once. Nothing was saved."));
            }
        }
        Ok(Self::Listed(listed))
    }

    fn names(&self, id: &str) -> bool {
        matches!(self, Self::Listed(listed) if listed.contains(id))
    }
}

#[derive(Debug, Default)]
struct Options {
    encoding: Option<String>,
    policy: Option<ImportPolicy>,
    replace: Ids,
    copy: Ids,
    approval: Option<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut options = Options::default();
    for arg in args {
        if let Some(value) = arg.strip_prefix("encoding=") {
            options.encoding = Some(value.to_owned());
        } else if let Some(value) = arg.strip_prefix("policy=") {
            options.policy = Some(super::workspace::manager_policy(value)?);
        } else if let Some(value) = arg.strip_prefix("replace=") {
            options.replace = Ids::parse("replace", value)?;
        } else if let Some(value) = arg.strip_prefix("copy=") {
            options.copy = Ids::parse("copy", value)?;
        } else if arg.contains('=') {
            return Err(format!("{arg} is not an option of lan import-file. The options are encoding=, policy=, replace= and copy=."));
        } else if options.approval.is_none() {
            super::direct_review::check_shape(arg)?;
            options.approval = Some((*arg).to_owned());
        } else {
            return Err("Give at most one PREVIEW_SHA256, the code the preview printed.".into());
        }
    }
    Ok(options)
}

/// The request for the file, before any choice about stored IDs. `default_policy` is read only for an XER file with no
/// `policy=`: the desktop takes the server's setting then.
fn file_request(file: &str, context: &str, options: &Options, default_policy: impl FnOnce() -> ImportPolicy) -> Result<FileRequest, String> {
    let context: sam_exchange::project_import::ImportContext = sam_compare::read_json(Path::new(context))?;
    let source = if file.to_lowercase().ends_with(".xml") {
        if options.encoding.is_some() || options.policy.is_some() {
            return Err("A SAM XML file carries its own encoding and has no Responsible Manager policy: leave out encoding= and policy=.".into());
        }
        FileSource::Xml { bytes: sam_commands::xml_exchange::read_xml(Path::new(file))? }
    } else {
        let encoding = options.encoding.clone().ok_or(
            "Say how the XER file is encoded: add encoding=windows1252 (the usual one for an XER file) or encoding=utf8.",
)?;
        sam_exchange::code_page::known(&encoding)?;
        let (bytes, read_as) = sam_exchange::code_page::told(sam_commands::read_xer(Path::new(file))?, &encoding)?;
        FileSource::Xer {
            bytes,
            encoding: read_as.name().to_owned(),
            policy: options.policy.unwrap_or_else(default_policy),
        }
    };
    Ok(FileRequest { source, context, expected_revisions: Default::default(), new_copies: Default::default() })
}

/// What to do with each project of the file whose ID the server holds: the revisions to replace and the IDs to add as
/// copies. Every held ID needs one explicit choice (a named ID beats `all`); nothing is chosen for the person.
fn choose(
    file_ids: &[String],
    held: &BTreeMap<String, i64>,
    replace: &Ids,
    copy: &Ids,
) -> Result<(BTreeMap<String, i64>, BTreeSet<String>), String> {
    for (word, ids) in [("replace", replace), ("copy", copy)] {
        if let Ids::Listed(listed) = ids {
            for id in listed {
                if !file_ids.contains(id) {
                    return Err(format!("{word}={id}: the file has no project {id}. Its projects are: {}. Nothing was changed.", file_ids.join(", ")));
                }
                if !held.contains_key(id) {
                    return Err(format!(
                        "{word}={id}: the server holds no project {id}, so it is added as it is and needs neither replace nor copy. Nothing was changed."
));
                }
            }
        }
    }
    let mut revisions = BTreeMap::new();
    let mut copies = BTreeSet::new();
    let mut open = Vec::new();
    for (id, revision) in held {
        let (replace_named, copy_named) = (replace.names(id), copy.names(id));
        if replace_named && copy_named {
            return Err(format!("{id} is named in both replace= and copy=: choose one. Nothing was changed."));
        }
        let replace_it = replace_named || (!copy_named && *replace == Ids::All && *copy != Ids::All);
        let copy_it = copy_named || (!replace_named && *copy == Ids::All && *replace != Ids::All);
        if replace_it {
            revisions.insert(id.clone(), *revision);
        } else if copy_it {
            copies.insert(id.clone());
        } else if *replace == Ids::All && *copy == Ids::All {
            return Err("replace=all and copy=all together do not say what to do with each project: name the IDs of one of them. Nothing was changed.".into());
        } else {
            open.push(format!("{id} (stored revision {revision})"));
        }
    }
    if !open.is_empty() {
        let first = held.keys().find(|id| !revisions.contains_key(*id) && !copies.contains(*id)).cloned().unwrap_or_default();
        return Err(format!(
            "The server already holds a project with the same ID as {} of the file: {}. Nothing was changed. Choose for each: \
             add replace={first} to replace the stored project with the file's (it must still be at the revision shown), or \
             copy={first} to add the file's project as a new project under the next free ID ({first}-1, {first}-2, ...). \
             replace=all or copy=all covers every one of them.",
            if open.len() == 1 { "a project".to_owned() } else { format!("{} projects", open.len()) },
            open.join(", ")
));
    }
    Ok((revisions, copies))
}

pub(super) fn run(args: &[&str]) -> Option<Result<u8, String>> {
    match args {
        ["import-file", origin, file, context, options @ ..] => Some(import_file(origin, file, context, options)),
        ["import-file", ..] => Some(Err("Use lan import-file SERVER_ORIGIN FILE CONTEXT.json [encoding=windows1252|utf8] [replace=IDS] [copy=IDS] [PREVIEW_SHA256]. Run lan --help for the choices. Nothing was saved.".into())),
        _ => None,
    }
}

fn prepare_import(origin: &str, file: &str, context: &str, options: &[&str]) -> Result<(Client, FileRequest, Options), String> {
    let options = parse_options(options)?;
    let client = Client::from_env(origin)?;
    let mut request = file_request(file, context, &options, || {
        client.admin_get::<sam_domain::admin_preferences::Preferences>("/api/v1/admin/preferences")
.ok().map(|preferences| preferences.settings.xer_responsible_manager).unwrap_or_default()
    })?;
    let (members, _) = request.members()?;
    let file_ids: Vec<String> = members.into_iter().map(|(_, document)| document.input.project.id).collect();
    let catalog = client.project_catalog().map_err(|e| e.to_string())?;
    let held: BTreeMap<String, i64> = catalog.projects.iter()
.filter(|project| file_ids.contains(&project.id)).map(|project| (project.id.clone(), project.revision)).collect();
    let (revisions, copies) = choose(&file_ids, &held, &options.replace, &options.copy)?;
    request.expected_revisions = revisions;
    request.new_copies = copies;
    Ok((client, request, options))
}

fn import_file(origin: &str, file: &str, context: &str, options: &[&str]) -> Result<u8, String> {
    // A lost commit reply is uncertain. Only explicit refusals confirm that the server saved nothing.
    let (client, request, options) = prepare_import(origin, file, context, options).map_err(before_save)?;
    let result = match &options.approval {
        Some(code) => client.commit_compat_import(request, code),
        None => client.preview_compat_import(&request),
    }.map_err(|e| e.to_string())?;
    super::print_json(&result)?;
    if options.approval.is_some() {
        eprintln!("Saved {} project(s) on the server.", result.import.projects.len());
    } else {
        eprintln!(
            "Nothing was saved. To save exactly this, run the same command again with --approve {} added at the end.",
            result.preview_sha256
);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_import_refusal_ends_with_one_no_save_sentence() {
        let message = before_save("Project ID contains U+200B. Remove it and try again.".into());
        assert!(message.ends_with("again. Nothing was saved."));
        assert_eq!(before_save(message.clone()), message);
    }

    fn held(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
        pairs.iter().map(|(id, revision)| ((*id).to_owned(), *revision)).collect()
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn a_stored_id_needs_an_explicit_replace_or_copy_and_the_refusal_says_how() {
        let held = held(&[("PRJ", 4)]);
        let error = choose(&ids(&["PRJ", "NEW"]), &held, &Ids::Nobody, &Ids::Nobody).unwrap_err();
        assert!(error.contains("PRJ (stored revision 4)") && error.contains("replace=PRJ") && error.contains("copy=PRJ"), "{error}");
        assert!(error.contains("Nothing was changed"), "{error}");
        let (revisions, copies) = choose(&ids(&["PRJ", "NEW"]), &held, &Ids::Listed(["PRJ".to_owned()].into()), &Ids::Nobody).unwrap();
        assert_eq!(revisions, BTreeMap::from([("PRJ".to_owned(), 4)]));
        assert!(copies.is_empty());
        let (revisions, copies) = choose(&ids(&["PRJ"]), &held, &Ids::Nobody, &Ids::All).unwrap();
        assert!(revisions.is_empty());
        assert_eq!(copies, BTreeSet::from(["PRJ".to_owned()]));
    }

    #[test]
    fn a_project_the_server_does_not_hold_needs_no_choice_and_wrong_choices_are_refused() {
        let (revisions, copies) = choose(&ids(&["NEW"]), &BTreeMap::new(), &Ids::Nobody, &Ids::Nobody).unwrap();
        assert!(revisions.is_empty() && copies.is_empty());
        let held = held(&[("PRJ", 2), ("OTHER", 7)]);
        let listed = |id: &str| Ids::Listed([id.to_owned()].into());
        assert!(choose(&ids(&["PRJ"]), &BTreeMap::new(), &listed("PRJ"), &Ids::Nobody).unwrap_err().contains("holds no project PRJ"));
        assert!(choose(&ids(&["PRJ"]), &held, &listed("ZZZ"), &Ids::Nobody).unwrap_err().contains("the file has no project ZZZ"));
        assert!(choose(&ids(&["PRJ"]), &held, &listed("PRJ"), &listed("PRJ")).unwrap_err().contains("both replace= and copy="));
        assert!(choose(&ids(&["PRJ"]), &held, &Ids::All, &Ids::All).unwrap_err().contains("do not say what to do"));
        // A named ID beats all: replace everything but add PRJ as a copy.
        let both = held.clone();
        let (revisions, copies) = choose(&ids(&["PRJ", "OTHER"]), &both, &Ids::All, &listed("PRJ")).unwrap();
        assert_eq!(revisions, BTreeMap::from([("OTHER".to_owned(), 7)]));
        assert_eq!(copies, BTreeSet::from(["PRJ".to_owned()]));
    }

    #[test]
    fn the_options_are_read_and_a_second_code_or_an_unknown_option_is_refused() {
        // The last word is the approval code the Preview printed (64 letters a-f and digits); "abc123" is refused as no code
        let options = parse_options(&["encoding=utf8", "policy=update_existing", "replace=A,B", "copy=all", "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"]).unwrap();
        assert_eq!(options.encoding.as_deref(), Some("utf8"));
        assert_eq!(options.policy, Some(ImportPolicy::UpdateExisting));
        assert_eq!(options.replace, Ids::Listed(["A".to_owned(), "B".to_owned()].into()));
        assert_eq!(options.copy, Ids::All);
        assert_eq!(options.approval.as_deref(), Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert!(parse_options(&["abc123"]).unwrap_err().contains("not the approval code"));
        assert!(parse_options(&["one", "two"]).is_err());
        assert!(parse_options(&["colour=blue"]).unwrap_err().contains("not an option"));
        assert!(parse_options(&["replace="]).is_err());
        // Round 6, R-B 4: a trailing comma and a repeated ID are refused in words, not accepted silently.
        let trailing = parse_options(&["copy=MGCC,"]).unwrap_err();
        assert!(trailing.contains("comma") && trailing.contains("Nothing was saved"), "{trailing}");
        let repeated = parse_options(&["replace=MGCC,MGCC"]).unwrap_err();
        assert!(repeated.contains("more than once") && repeated.contains("MGCC"), "{repeated}");
        assert!(parse_options(&["copy=A, B"]).is_ok());
    }

    #[test]
    fn the_file_name_picks_the_format_and_an_xer_file_needs_its_encoding() {
        let folder = std::env::temp_dir().join(format!("sam-import-file-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let context = folder.join("context.json");
        std::fs::write(&context, r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}"#).unwrap();
        let (xer, xml) = (folder.join("plan.xer"), folder.join("plan.xml"));
        std::fs::write(&xer, b"ERMHDR\t20.12\n").unwrap();
        std::fs::write(&xml, b"<Project/>").unwrap();
        let (xer, xml, context) = (xer.to_string_lossy().into_owned(), xml.to_string_lossy().into_owned(), context.to_string_lossy().into_owned());
        let with_encoding = parse_options(&["encoding=windows1252"]).unwrap();
        let request = file_request(&xer, &context, &with_encoding, || ImportPolicy::DoNotImport).unwrap();
        match request.source {
            FileSource::Xer { encoding, policy, .. } => {
                assert_eq!(encoding, "windows1252");
                assert_eq!(policy, ImportPolicy::DoNotImport, "no policy= takes the server's setting");
            }
            other => panic!("an .xer file is an XER import, not {other:?}"),
        }
        assert!(file_request(&xer, &context, &Options::default(), || ImportPolicy::default()).unwrap_err().contains("encoding=windows1252"));
        assert!(file_request(&xer, &context, &parse_options(&["encoding=latin9"]).unwrap(), || ImportPolicy::default()).is_err());
        let request = file_request(&xml, &context, &Options::default(), || ImportPolicy::default()).unwrap();
        assert!(matches!(request.source, FileSource::Xml { .. }), "an .xml file is a SAM XML import");
        assert!(file_request(&xml, &context, &with_encoding, || ImportPolicy::default()).unwrap_err().contains("carries its own encoding"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
