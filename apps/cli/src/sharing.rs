//! Sharing one project of a SAM server from the command line.
use sam_domain::sharing::{Change, Role, link_address, project_address};
use sam_lan_client::Client;

const USE: &str = "Use lan share SERVER_ORIGIN PROJECT_ID, alone to see who has it, or with one change:
  add EMAIL_OR_ACCOUNT viewer|commenter|editor
  role ACCOUNT viewer|commenter|editor
  remove ACCOUNT
  link viewer|commenter|editor|off
  costs show|hide
  editors-share on|off
Each change is saved at once.";

fn role(word: &str) -> Result<Role, String> { Role::parse(word).ok_or_else(|| format!("{word:?} is not a role: viewer, commenter or editor. Nothing was changed.")) }

fn change(words: &[&str]) -> Result<Change, String> {
    Ok(match words {
        ["add", who, as_] => Change::Add { who: (*who).into(), role: role(as_)? },
        ["role", account, as_] => Change::Role { account: (*account).into(), role: role(as_)? },
        ["remove", account] => Change::Remove { account: (*account).into() },
        ["link", "off"] => Change::Link { role: None },
        ["link", as_] => Change::Link { role: Some(role(as_)?) },
        ["costs", how @ ("show" | "hide")] => Change::Costs { shown: *how == "show" },
        ["editors-share", how @ ("on" | "off")] => Change::EditorsShare { on: *how == "on" },
        _ => return Err(format!("{USE}\nNothing was changed.")),
    })
}

pub fn lan(args: &[&str]) -> Option<Result<u8, String>> {
    let ["share", rest @ ..] = args else { return None };
    let [origin, id, words @ ..] = rest else { return Some(Err(USE.into())) };
    Some(run(origin, id, words))
}

fn run(origin: &str, id: &str, words: &[&str]) -> Result<u8, String> {
    let change = if words.is_empty() { None } else { Some(change(words)?) };
    let client = Client::from_env(origin)?;
    let (sharing, message) = match change {
        None => (client.sharing(id).map_err(|e| e.to_string())?, None),
        Some(change) => { let done = client.change_sharing(id, &change).map_err(|e| e.to_string())?; (done.sharing, Some(done.message)) }
    };
    let address = sharing.token.as_ref().map_or_else(|| project_address(origin, id), |token| link_address(origin, token));
    super::print_json(&serde_json::json!({ "message": message, "address": address, "sharing": sharing }))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_become_one_change_or_none() {
        assert_eq!(change(&["add", "dana@example.com", "editor"]).unwrap(), Change::Add { who: "dana@example.com".into(), role: Role::Editor });
        assert_eq!(change(&["link", "off"]).unwrap(), Change::Link { role: None });
        assert_eq!(change(&["costs", "hide"]).unwrap(), Change::Costs { shown: false });
        for wrong in [&["add", "dana@example.com"][..], &["link", "owner"], &["costs", "yes"], &["editors-share"], &["remove", "a", "b"]] {
            assert!(change(wrong).unwrap_err().contains("Nothing was changed"), "{wrong:?}");
        }
    }
}
