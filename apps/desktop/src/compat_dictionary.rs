//! Pieces shared by the standard enterprise dictionary windows (Cost Accounts, OBS, Funding Sources, Project Portfolios,
//! Print, which writes the window's table as a printable HTML page beside the workspace.
use crate::lang::{told, tr};
use eframe::egui;
use std::path::Path;

/// sweep: SAM's own columns gave each button its text's width, 40 to 65 points).
pub(crate) const COLUMN_BUTTON: egui::Vec2 = egui::vec2(108., 25.);

/// One button of the standard side column in a list window that draws its own column (the dialog frame's column is
/// found drawing their commands in rows or at their text's width.
pub(crate) fn column_button(ui: &mut egui::Ui, enabled: bool, button: egui::Button<'_>) -> egui::Response {
    crate::dialogs::side_button(ui, enabled, button.min_size(COLUMN_BUTTON))
}

/// What a "Display:..." menu item does when it is not a greyed caption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DisplayAct {
    /// The window's details pane (the standard "<window> Details" item), shown or hidden.
    Details,
    /// Print Preview: the same page Print writes.
    Print,
    ExpandAll,
    CollapseAll,
    /// Table Font and Row...: The standard dialog over the window's own font and row height (screenblk3, table_style.rs).
    TableFont,
}

/// Which of the standard four tree arrows beside a dictionary tree are live for the chosen row (Funding Sources, Roles, Cost
/// with a child, has only Move Down live; ENG.ENG.SITE, first of two roles under ENG, has Move Left and Move Down; screens2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TreeArrows {
    /// Out one level: the row has a parent.
    pub left: bool,
    /// In one level, under the row above it at the same level.
    pub right: bool,
    /// Before the row above it at the same level.
    pub up: bool,
    /// After the row below it at the same level.
    pub down: bool,
}

impl TreeArrows {
    /// The arrows for a row at place `at` among `siblings` rows under the same parent (`has_parent` false at the top
    /// level). With no row chosen every arrow is greyed ([`TreeArrows::default`]).
    pub(crate) fn of(has_parent: bool, at: usize, siblings: usize) -> Self {
        Self { left: has_parent, right: at > 0, up: at > 0, down: at + 1 < siblings }
    }
}

/// Which arrow of the standard move pad was pressed this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ArrowPress {
    pub left: bool,
    pub up: bool,
    pub down: bool,
    pub right: bool,
}

/// > OBS and Activity Codes: Move Left 29 x 42 at the column's left edge, Move Up over Move Down 50 x 21 each beside it,
/// 34 x 25 buttons in a looser cross). `can` greys the arrows that cannot move the chosen row.
pub(crate) fn arrow_pad(ui: &mut egui::Ui, can: TreeArrows) -> ArrowPress {
    crate::list_dialog::move_buttons(ui, can)
}

/// One entry of a "Display:..." menu.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Item {
    /// A caption of the reference's menu with nothing behind it in SAM: it is not drawn (29 Dec 2026). Expand All and Collapse All are
    /// drawn greyed while the list has nothing to fold.
    Off(&'static str),
    Do(&'static str, DisplayAct),
    Sep,
}

/// The standard menu of a tree window: Details, Chart
/// View, Find, Print Preview, Arrange and Align Children, Columns, Table Font and Row, Chart Box Template, Chart Font
/// and Colors, Filter By, Zoom, Expand All, Collapse All. `details` is the item's caption; it is ticked while shown.
pub(crate) fn tree_items(details: &'static str) -> Vec<Item> {
    vec![
        Item::Do(details, DisplayAct::Details),
        Item::Off("Chart View"),
        Item::Sep,
        Item::Off("Find"),
        Item::Off("Find Next"),
        Item::Do("Print Preview", DisplayAct::Print),
        Item::Sep,
        Item::Off("Arrange Children"),
        Item::Off("Align Children"),
        Item::Sep,
        Item::Off("Columns"),
        Item::Off("Table Font and Row..."),
        Item::Off("Chart Box Template"),
        Item::Off("Chart Font and Colors..."),
        Item::Off("Filter By"),
        Item::Off("Zoom"),
        Item::Sep,
        Item::Do("Expand All", DisplayAct::ExpandAll),
        Item::Do("Collapse All", DisplayAct::CollapseAll),
    ]
}

/// The standard menu of the Cost Accounts window: Details
/// (ticked), Chart View, Find, Print Preview, Arrange and Align Children, Table Font and Row, Chart Box Template, Chart
/// Font and Colors, Filter By, Zoom, Expand All, Collapse All: no Find Next and no Columns. The standard behaviour greys Expand All and
/// Collapse All while the list has no account under another (`tree`).
pub(crate) fn cost_account_items(details: &'static str, tree: bool) -> Vec<Item> {
    // The standard behaviour enables Table Font and Row here; SAM opens it over the window's own settings.
    tree_menu(details, tree, &["Find Next", "Columns"])
.into_iter()
.map(|item| match item {
            Item::Off("Table Font and Row...") => Item::Do("Table Font and Row...", DisplayAct::TableFont),
            other => other,
        })
.collect()
}

/// The standard menu of the Funding Sources window: as Cost Accounts, without Filter By.
pub(crate) fn funding_items(details: &'static str, tree: bool) -> Vec<Item> {
    tree_menu(details, tree, &["Find Next", "Columns", "Filter By"])
}

/// `tree_items` without the captions the standard behaviour leaves out of a window, Expand and Collapse All greyed with nothing to fold.
fn tree_menu(details: &'static str, tree: bool, without: &[&str]) -> Vec<Item> {
    tree_items(details)
.into_iter()
.filter(|item| !matches!(item, Item::Off(caption) if without.contains(caption)))
.map(|item| match item {
            Item::Do("Expand All", _) if !tree => Item::Off("Expand All"),
            Item::Do("Collapse All", _) if !tree => Item::Off("Collapse All"),
            other => other,
        })
.collect()
}

/// The standard menu of a list window (Project Portfolios, User Defined Fields): Details, Find, Find Next, Print Preview, Table
/// Font and Row.
pub(crate) fn list_items(details: Option<&'static str>) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(details) = details {
        items.push(Item::Do(details, DisplayAct::Details));
        items.push(Item::Sep);
    }
    items.extend([Item::Off("Find"), Item::Off("Find Next"), Item::Do("Print Preview", DisplayAct::Print), Item::Off("Table Font and Row...")]);
    items
}

fn details_key(window: &str) -> egui::Id {
    egui::Id::new(("dictionary-details", window))
}
/// Whether the window's details pane is shown (it is, until the planner unticks it).
pub(crate) fn details_shown(ctx: &egui::Context, window: &str) -> bool {
    ctx.data(|d| d.get_temp::<bool>(details_key(window))).unwrap_or(true)
}

/// The items a menu draws: without the ones that never do anything, and without a separator that is left at an end or beside another.
fn drawn_items(items: &[Item]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for item in items {
        match item {
            Item::Off("Expand All" | "Collapse All") | Item::Do(..) => out.push(*item),
            Item::Off(_) => {}
            Item::Sep => if out.last().is_some_and(|last| !matches!(last, Item::Sep)) { out.push(Item::Sep) },
        }
    }
    if matches!(out.last(), Some(Item::Sep)) { out.pop(); }
    out
}

/// The "Display:..." menu button; the item chosen, if any. Details is a tick that persists per window kind.
pub(crate) fn display_menu(ui: &mut egui::Ui, window: &str, caption: &str, items: &[Item]) -> Option<DisplayAct> {
    let mut chosen = None;
    let drawn = drawn_items(items);
    if drawn.is_empty() {
        crate::kit::display_caption(ui, caption);
        return None;
    }
    crate::kit::display_menu(ui, caption, |ui| {
        for item in &drawn {
            match *item {
                Item::Sep => {
                    crate::kit::rule(ui);
                }
                Item::Off(label) => {
                    ui.add_enabled(false, egui::Button::new(told(label))).on_disabled_hover_text(tr("This list has nothing to expand or collapse."));
                }
                Item::Do(label, DisplayAct::Details) => {
                    let mut on = details_shown(ui.ctx(), window);
                    if ui.checkbox(&mut on, told(label)).clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(details_key(window), on));
                        chosen = Some(DisplayAct::Details);
                        ui.close();
                    }
                }
                Item::Do(label, act) => {
                    if ui.button(told(label)).clicked() {
                        chosen = Some(act);
                        ui.close();
                    }
                }
            }
        }
    });
    chosen
}

/// Each row's (depth, index) in tree order, children under their parent in the rows' own order. A row whose parent is
/// missing is shown at the top, and a parent cycle is cut, so every row appears once.
pub(crate) fn tree_order<'a, T>(rows: &'a [T], id: impl Fn(&'a T) -> &'a str, parent: impl Fn(&'a T) -> Option<&'a str>) -> Vec<(usize, usize)> {
    let known: std::collections::BTreeSet<&str> = rows.iter().map(&id).collect();
    let top = |i: usize| parent(&rows[i]).is_none_or(|p| !known.contains(p));
    let mut out = Vec::with_capacity(rows.len());
    let mut seen = vec![false; rows.len()];
    fn walk<'a, T>(rows: &'a [T], id: &impl Fn(&'a T) -> &'a str, parent: &impl Fn(&'a T) -> Option<&'a str>, at: usize, depth: usize, seen: &mut [bool], out: &mut Vec<(usize, usize)>) {
        if seen[at] {
            return;
        }
        seen[at] = true;
        out.push((depth, at));
        for (child, row) in rows.iter().enumerate() {
            if parent(row) == Some(id(&rows[at])) {
                walk(rows, id, parent, child, depth + 1, seen, out);
            }
        }
    }
    for i in (0..rows.len()).filter(|&i| top(i)) {
        walk(rows, &id, &parent, i, 0, &mut seen, &mut out);
    }
    for i in 0..rows.len() {
        walk(rows, &id, &parent, i, 0, &mut seen, &mut out);
    }
    out
}

/// Mark `rect` (a window's list of rows) as a grid with `name`, so the list is one named control for a screen reader and
pub(crate) fn mark_grid(ui: &mut egui::Ui, rect: egui::Rect, name: &str) {
    let response = ui.interact(rect, egui::Id::new(("compat-dictionary-grid", name)), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Grid, true, name));
}

/// A button of the standard small message boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Ok,
    Yes,
    No,
    Cancel,
}

/// The standard message box (an Information or confirmation box over the window): `title`, the text, and the buttons in the standard
/// order. Returns the button pressed; Escape answers Cancel, as in the standard behaviour.
pub(crate) fn message_box(ctx: &egui::Context, id: &str, title: &str, text: &str, buttons: &[Answer]) -> Option<Answer> {
    let mut answer = None;
    egui::Window::new(told(title))
.id(egui::Id::new(("compat-message-box", id)))
        // Over the window's own modal (which is at Foreground): a Middle-order box under it cannot be clicked at all.
.order(egui::Order::Foreground)
.collapsible(false)
.resizable(false)
.anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
.show(ctx, |ui| {
            ui.label(told(text));
            ui.add_space(crate::layout::SP_SM);
            crate::kit::row(ui, |ui| {
                for b in buttons {
                    let name = match b {
                        Answer::Ok => "OK",
                        Answer::Yes => "Yes",
                        Answer::No => "No",
                        Answer::Cancel => "Cancel",
                    };
                    if ui.button(name).clicked() {
                        answer = Some(*b);
                    }
                }
            });
        });
    if answer.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        answer = Some(Answer::Cancel);
    }
    answer
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The window's table as a printable page.
pub(crate) fn print_html(title: &str, header: &[&str], rows: &[Vec<String>]) -> String {
    let mut html = format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>{0}</title><style>body{{font-family:Segoe UI,Arial,sans-serif}}table{{border-collapse:collapse}}td,th{{border:1px solid #888;padding:3px 8px;text-align:left}}</style></head><body><h2>{0}</h2><table><tr>", escape(title));
    for h in header {
        html.push_str(&format!("<th>{}</th>", escape(h)));
    }
    html.push_str("</tr>");
    for row in rows {
        html.push_str("<tr>");
        for cell in row {
            html.push_str(&format!("<td>{}</td>", escape(cell)));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table></body></html>");
    html
}

/// Write the page beside the workspace under a name not yet taken; the message to show.
pub(crate) fn write_print(workspace: &Path, stem: &str, html: &str) -> Result<String, String> {
    let folder = workspace.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut path = folder.join(format!("{stem}.html"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = folder.join(format!("{stem}-{n}.html"));
    }
    crate::files::write_io(&path, html.as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(format!("{stem} written to {}; open it in a browser to print.", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_order_puts_children_under_parents_and_keeps_every_row() {
        let rows = [("B", Some("A")), ("A", None), ("C", Some("B")), ("D", Some("MISSING")), ("X", Some("Y")), ("Y", Some("X"))];
        let order = tree_order(&rows, |r| r.0, |r| r.1);
        assert_eq!(order.len(), rows.len());
        let shown: Vec<(usize, &str)> = order.iter().map(|&(d, i)| (d, rows[i].0)).collect();
        assert_eq!(&shown[..4], &[(0, "A"), (1, "B"), (2, "C"), (0, "D")]);
    }

    /// The standard arrows follow the row's place in its tree (C03 c03-funding, c03-roles-selected; screens2).
    #[test]
    fn tree_arrows_follow_the_rows_place_like_compat() {
        // Capital programme: first of two top-level sources: only Move Down.
        assert_eq!(TreeArrows::of(false, 0, 2), TreeArrows { left: false, right: false, up: false, down: true });
        // ENG.ENG.SITE: first of two roles under ENG: Move Left and Move Down.
        assert_eq!(TreeArrows::of(true, 0, 2), TreeArrows { left: true, right: false, up: false, down: true });
        // A lone top-level row: every arrow greyed (the dump's one funding source).
        assert_eq!(TreeArrows::of(false, 0, 1), TreeArrows::default());
        // The last of three under a parent: Left, Right and Up.
        assert_eq!(TreeArrows::of(true, 2, 3), TreeArrows { left: true, right: true, up: true, down: false });
    }

    #[test]
    fn print_page_escapes_cells() {
        let html = print_html("Cost Accounts", &["ID"], &[vec!["<A&B>".into()]]);
        assert!(html.contains("<td>&lt;A&amp;B&gt;</td>"));
    }
}
