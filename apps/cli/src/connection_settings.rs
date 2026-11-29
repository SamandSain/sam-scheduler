use sam_storage::{Workspace, connection_settings::{CERTIFICATE_PIN_WARNING, Settings}};
use std::path::Path;

pub const HELP: &str = "Database connection settings (standalone SAM metadata)
  connection-settings WORKSPACE_DB show
  connection-settings WORKSPACE_DB preview /readtimeout=SECONDS [/trustcert=SHA256_HEX]
  connection-settings WORKSPACE_DB commit /readtimeout=SECONDS [/trustcert=SHA256_HEX] APPROVED_SHA256
Use /readtimeout= to clear the setting. /trustcert= pins ONE SQL Server certificate (its SHA-256, 64 hex digits); leave it out to clear the pin.
Driver enforcement belongs to database profiles.";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        [db, "show"] => {
            let settings = Workspace::open_read_only(Path::new(db))?.connection_settings()?;
            println!("Read Timeout  {}", settings.read_timeout_label());
            println!("Certificate pin  {}", settings.certificate_pin_label());
            if settings.trusted_certificate.is_some() {
                println!("{CERTIFICATE_PIN_WARNING}");
            }
        }
        [db, verb @ ("preview" | "commit"), rest @ ..] => {
            let (argument, pin, approved) = match (*verb, rest) {
                ("preview", [argument]) => (*argument, "", None),
                ("preview", [argument, pin]) => (*argument, *pin, None),
                ("commit", [argument, approved]) => (*argument, "", Some(*approved)),
                ("commit", [argument, pin, approved]) => (*argument, *pin, Some(*approved)),
                _ => return Err(HELP.into()),
            };
            let value = argument
.strip_prefix("/readtimeout=")
.ok_or("Use /readtimeout=SECONDS.")?;
            let pin = if pin.is_empty() { "" } else { pin.strip_prefix("/trustcert=").ok_or("Use /trustcert=SHA256_HEX.")? };
            let settings = Settings::parse_read_timeout(value)?.with_certificate_pin(pin)?;
            let path = Path::new(db);
            let preview = Workspace::open_read_only(path)?.preview_connection_settings(settings)?;
            if let Some(approved) = approved {
                if preview.digest()? != approved {
                    return Err("Connection Settings changed since Preview.".into());
                }
                let saved =
                    Workspace::open(path)?.commit_connection_settings(&preview, approved)?;
                println!("Read Timeout saved. {}  Certificate pin: {}", saved.read_timeout_label(), saved.certificate_pin_label());
                if saved.trusted_certificate.is_some() {
                    println!("{CERTIFICATE_PIN_WARNING}");
                }
            } else {
                println!(
                    "Read Timeout  {} → {}\nCertificate pin  {} → {}\nApprove with {}",
                    preview.before.read_timeout_label(),
                    preview.after.read_timeout_label(),
                    preview.before.certificate_pin_label(),
                    preview.after.certificate_pin_label(),
                    preview.digest()?
);
                if preview.after.trusted_certificate.is_some() {
                    println!("{CERTIFICATE_PIN_WARNING}");
                }
            }
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
