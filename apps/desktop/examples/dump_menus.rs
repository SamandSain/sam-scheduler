//! Prints the desktop window's menus, toolbars, window tabs and detail tabs as
//! JSON, one row per item, from the lists the window draws. Toolbar buttons
//! hides by default (and Sam doesn't draw) are listed apart, under
//! "hidden_by_default".
//!
//! cargo run -p sam-desktop --example dump_menus -- <out.json>
//!
//! Right-click menus are printed from the same data used to draw them.

/// The window's critical-paths actions (the full module needs the app); only the enum menus.rs names.
#[allow(dead_code)]
mod critical_paths {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Act {
        Show,
        More,
        Fewer,
        Select,
        Unavailable,
    }
}

#[path = "../../../crates/ui-kit/src/menus.rs"]
#[allow(dead_code)] // the window's half of the lists (commands, enable rules) is unused here
mod menus;

use serde_json::json;

fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
.args(args)
.current_dir(env!("CARGO_MANIFEST_DIR"))
.output()
.ok()?;
    out.status
.success()
.then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("Usage: dump_menus <out.json>");
        std::process::exit(2);
    };
    let rows = menus::dump::rows();
    let hidden = menus::dump::toolbar_rows(false);
    let print = |r: &menus::dump::Row| {
        json!({
            "kind": r.kind,
            "place": r.place,
            "caption": r.caption,
            "label": r.label,
            "order": r.order,
            "shortcut": r.shortcut,
            "submenu": r.submenu,
            "wired": r.wired,
            "begins_group": r.begins_group,
            "hover": r.hover,
            "action": r.action,
            "dock": r.dock,
        })
    };
    let commit = git(&["rev-parse", "--short=7", "HEAD"]);
    let changed = git(&["status", "--porcelain", "--", "."]).map(|s| !s.is_empty());
    let json = json!({
        "app": "Sam Scheduler desktop (apps/desktop)",
        "commit": commit,
        "uncommitted_changes_in_apps_desktop": changed,
        "source": "apps/desktop/src/menus.rs (drawn by app.rs and resources.rs)",
        "right_click_menus": menus::CONTEXT_MENUS.iter().map(|(place, _)| *place).collect::<Vec<_>>(),
        "fields": {
            "place": "where the item is: Main menu > File, Toolbar > Standard, Activities > details",
            "caption": "the text shown, without the shortcut",
            "label": "the exact text drawn",
            "order": "1-based position in its place, separators not counted",
            "shortcut": "the key shown beside the item (toolbar: named in its hover text)",
            "submenu": "opens a submenu",
            "wired": "runs a real action; false for a disabled stub or a tab without its own content",
            "begins_group": "a separator comes before it",
            "action": "the command it runs (for checking that no command is lost)",
            "dock": "toolbars: where each bar docks: Left, Right or Top(row)"
        },
        "rows": rows.iter().map(print).collect::<Vec<_>>(),
        "hidden_by_default": hidden.iter().map(print).collect::<Vec<_>>(),
    });
    let text = serde_json::to_string_pretty(&json).expect("rows serialize") + "\n";
    if let Err(e) = std::fs::write(&out, text) {
        eprintln!("Cannot write {out}: {e}");
        std::process::exit(1);
    }
    println!("{} rows written to {out}", rows.len());
}
