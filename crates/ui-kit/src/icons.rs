//! SAM's own colour icons (DESIGN-MEMORY.md "Look: colour, icons and type"): one for every toolbar button and menu
//! command, painted by egui from shape data on a 24-unit grid. The data is generated from tools/icons/icons.py into
//! icons_data.rs; change an icon there and every toolbar and menu that uses it changes together. Original artwork drawn
//! from primitives; nothing is copied or traced from the standard behaviour.
//!
//! Choice and toggle items (View > Toolbars > each bar, Filter By and Group choices, Chart Box Template choices,
//! Recent Projects slots, and every menu switch drawn as a check box) show their check mark instead of an icon, as
//! Windows menus do. A disabled button draws its icon in one grey palette, never in faded colour.
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::menus::{self, Cmd, Entry, Pane, Tool};

#[path = "icons_data.rs"]
mod data;
pub use data::IconId;
use data::{F, Palette, S, T};

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn family(f: F) -> usize {
    match f {
        F::Blue => 0,
        F::Copper => 1,
        F::Green => 2,
        F::Teal => 3,
        F::Violet => 4,
        F::Gold => 5,
        F::Red => 6,
        F::Slate => 7,
    }
}

fn color(t: T, p: &Palette) -> Option<Color32> {
    Some(match t {
        T::None => return None,
        T::Fill(f) => rgb(p.families[family(f)][0]),
        T::Hi(f) => rgb(p.families[family(f)][1]),
        T::Line(f) => rgb(p.families[family(f)][2]),
        T::Tint(f) => rgb(p.families[family(f)][3]),
        T::Deep(f) => rgb(p.families[family(f)][4]),
        // A lit face's flat colour is its fill; `gradient` paints the top-lit blend over it.
        T::Grad(f) => rgb(p.families[family(f)][0]),
        T::Vgrad(_, bottom, _) => rgb(bottom),
        T::Paper => rgb(p.paper),
        T::PaperDeep => rgb(p.paper_deep),
        T::Ink => rgb(p.ink),
        T::Neutral => rgb(p.neutral),
        T::White => rgb(p.white),
        T::Halo => rgb(p.halo),
        T::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    })
}

/// The vertical gradient of a face token: top colour, bottom colour, and where (0..1 of the face height) the bottom colour
/// is reached. Family faces ("lit" faces: top to fill by 55 per cent, then flat) are the Depth treatment; the app mark has its own.
fn gradient(t: T, p: &Palette) -> Option<(Color32, Color32, f32)> {
    match t {
        T::Grad(f) if p.families[family(f)][5] != p.families[family(f)][0] => Some((rgb(p.families[family(f)][5]), rgb(p.families[family(f)][0]), 0.55)),
        T::Vgrad(top, bottom, at) => Some((rgb(top), rgb(bottom), f32::from(at) / 100.)),
        _ => None,
    }
}

/// Keeps the part of a convex polygon above (`keep_above`) or below the horizontal line y = `cut`.
fn clip_y(poly: &[Pos2], cut: f32, keep_above: bool) -> Vec<Pos2> {
    let inside = |p: Pos2| if keep_above { p.y <= cut } else { p.y >= cut };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if inside(a) {
            out.push(a);
        }
        if inside(a) != inside(b) {
            let t = (cut - a.y) / (b.y - a.y);
            out.push(Pos2::new(a.x + (b.x - a.x) * t, cut));
        }
    }
    out
}

/// Paints a convex face lit from above: the flat bottom colour (anti-aliased by egui), then the top band over it as a mesh
/// whose vertex colours are the blend at each vertex's height (a straight blend is exact between vertices of a linear ramp).
fn lit_face(painter: &egui::Painter, poly: &[Pos2], (top, bottom, at): (Color32, Color32, f32)) {
    painter.add(Shape::convex_polygon(poly.to_vec(), bottom, Stroke::NONE));
    let (y0, y1) = poly.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    if y1 - y0 < 0.01 {
        return;
    }
    let cut = y0 + (y1 - y0) * at;
    let band = if at >= 1. { poly.to_vec() } else { clip_y(poly, cut, true) };
    if band.len() < 3 {
        return;
    }
    let blend = |y: f32| {
        let t = ((y - y0) / (cut - y0).max(0.01)).clamp(0., 1.);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Color32::from_rgb(mix(top.r(), bottom.r()), mix(top.g(), bottom.g()), mix(top.b(), bottom.b()))
    };
    let mut mesh = egui::epaint::Mesh::default();
    for p in &band {
        mesh.colored_vertex(*p, blend(p.y));
    }
    for i in 1..band.len() as u32 - 1 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

fn rounded_rect_points(area: Rect, r: f32) -> Vec<Pos2> {
    let r = r.min(area.width() / 2.).min(area.height() / 2.);
    if r < 0.2 {
        return vec![area.left_top(), area.right_top(), area.right_bottom(), area.left_bottom()];
    }
    let mut out = Vec::new();
    for (corner, start) in [(area.right_top() + Vec2::new(-r, r), -90.), (area.right_bottom() + Vec2::new(-r, -r), 0.), (area.left_bottom() + Vec2::new(r, -r), 90.), (area.left_top() + Vec2::new(r, r), 180.)] {
        for i in 0..=6 {
            let a = (start + 15. * i as f32).to_radians();
            out.push(corner + Vec2::new(a.cos(), a.sin()) * r);
        }
    }
    out
}

/// Paints `icon` filling the square centred in `rect`; `enabled: false` uses the grey disabled palette.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: IconId, enabled: bool) {
    let palette = if enabled { &data::LIGHT } else { &data::DISABLED };
    let k = rect.width().min(rect.height()) / 24.;
    let origin = rect.center() - Vec2::splat(12. * k);
    // In a program that starts at the right (mirror.rs) only the icons that point somewhere are turned with it.
    let upright = crate::mirror::is_on() && !matches!(icon, IconId::Undo | IconId::Redo | IconId::MoveLeft | IconId::MoveRight);
    let at = |x: f32, y: f32| Pos2::new(origin.x + (if upright { 24. - x } else { x }) * k, origin.y + y * k);
    let points = |pts: &[[f32; 2]]| pts.iter().map(|p| at(p[0], p[1])).collect::<Vec<_>>();
    let stroke = |t: T, sw: f32| color(t, palette).map_or(Stroke::NONE, |c| Stroke::new(sw * k, c));
    for shape in data::SHAPES[icon as usize] {
        match *shape {
            S::Rect { x, y, w, h, r, fill, stroke: s, sw } => {
                let radius = CornerRadius::same((r * k).round().clamp(0., 255.) as u8);
                let area = Rect::from_two_pos(at(x, y), at(x + w, y + h));
                if let Some(g) = gradient(fill, palette) {
                    lit_face(painter, &rounded_rect_points(area, r * k), g);
                    continue;
                }
                painter.rect(area, radius, color(fill, palette).unwrap_or(Color32::TRANSPARENT), stroke(s, sw), StrokeKind::Middle);
            }
            S::Circle { cx, cy, r, fill, stroke: s, sw } => {
                if let Some(g) = gradient(fill, palette) {
                    let pts = (0..32).map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / 32.;
                        at(cx + r * a.cos(), cy + r * a.sin())
                    });
                    lit_face(painter, &pts.collect::<Vec<_>>(), g);
                    continue;
                }
                painter.circle(at(cx, cy), r * k, color(fill, palette).unwrap_or(Color32::TRANSPARENT), stroke(s, sw));
            }
            S::Ellipse { cx, cy, rx, ry, fill, stroke: s, sw } => {
                if let Some(g) = gradient(fill, palette) {
                    let pts = (0..32).map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / 32.;
                        at(cx + rx * a.cos(), cy + ry * a.sin())
                    });
                    lit_face(painter, &pts.collect::<Vec<_>>(), g);
                    continue;
                }
                let radius = Vec2::new(rx * k, ry * k);
                if let Some(c) = color(fill, palette) {
                    painter.add(Shape::ellipse_filled(at(cx, cy), radius, c));
                }
                if color(s, palette).is_some() {
                    painter.add(Shape::ellipse_stroke(at(cx, cy), radius, stroke(s, sw)));
                }
            }
            S::Poly { pts, fill, stroke: s, sw } if gradient(fill, palette).is_some() => {
                lit_face(painter, &points(pts), gradient(fill, palette).unwrap_or((Color32::WHITE, Color32::WHITE, 1.)));
                let _ = (s, sw);
            }
            S::Poly { pts, fill, stroke: s, sw } => match color(fill, palette) {
                Some(c) => {
                    painter.add(Shape::convex_polygon(points(pts), c, stroke(s, sw)));
                }
                None => {
                    painter.add(Shape::closed_line(points(pts), stroke(s, sw)));
                }
            },
            S::Line { pts, stroke: s, sw, dash } => {
                let Some(c) = color(s, palette) else { continue };
                let path = points(pts);
                let line = Stroke::new(sw * k, c);
                match dash {
                    Some([on, off]) => painter.extend(Shape::dashed_line(&path, line, on * k, off * k)),
                    None => {
                        // Round caps, as the masters draw them: egui strokes end square.
                        if sw * k >= 1.4 {
                            for end in [path[0], path[path.len() - 1]] {
                                painter.circle_filled(end, sw * k / 2., c);
                            }
                        }
                        painter.add(Shape::line(path, line));
                    }
                }
            }
        }
    }
}

/// The icon as a button or menu atom, painted at the rect the layout gives it (grey when the widget is disabled).
pub fn atom<'a>(icon: IconId, size: f32) -> egui::Atom<'a> {
    egui::Atom::paint(Vec2::splat(size), move |ui, args| paint(ui.painter(), args.rect, icon, ui.is_enabled()))
}

/// Empty space the size of an icon, so captions without one line up with those that have one.
pub fn blank<'a>(size: f32) -> egui::Atom<'a> {
    egui::Atom::paint(Vec2::splat(size), |_, _| {})
}

/// Whether a menu item is a choice or a toggle that shows its check mark instead of an icon.
pub fn is_choice(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::Language(_) | Cmd::RecentProject(_) | Cmd::ToggleToolbar(_) | Cmd::ProjectsFilter(_) | Cmd::ProjectsGroup(_) | Cmd::ProjectsColumns(_) | Cmd::ProjectsGroupBy(_) | Cmd::ShowTop(_) | Cmd::ShowBottom(_) | Cmd::LaunchDocument | Cmd::LaunchPart(_) | Cmd::AdditionalActivities | Cmd::ChartTemplate(0..=3))
}

/// The icon of the menu command a dialog or section title names ("Schedule" for Tools > Schedule..., "Calendars"
/// for Enterprise > Calendars...), so a dialog's title carries its command's icon. Titles that name no command have none.
pub fn for_title(title: &str) -> Option<IconId> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    fn key(text: &str) -> String {
        text.trim().trim_end_matches('…').trim_end_matches("...").trim().to_lowercase()
    }
    fn index(list: &'static [Entry], map: &mut HashMap<String, IconId>) {
        for entry in list {
            match *entry {
                Entry::Item { caption, cmd, .. } => {
                    if let Some(icon) = for_command(cmd, caption, list) {
                        map.entry(key(caption)).or_insert(icon);
                    }
                }
                Entry::Menu(_, sub) => index(sub, map),
                Entry::Separator => {}
            }
        }
    }
    static TITLES: OnceLock<HashMap<String, IconId>> = OnceLock::new();
    let titles = TITLES.get_or_init(|| {
        let mut map = HashMap::new();
        for (_, list) in menus::MAIN_MENU {
            index(list, &mut map);
        }
        map
    });
    // A title that says more than its command ("Spell Check — activity names", "Global Calendar: STANDARD-5D",
    let full = key(title);
    let head = [" \u{2014} ", " \u{2013} ", " \u{b7} ", ": "].iter().fold(full.as_str(), |t, sep| t.split(*sep).next().unwrap_or(t)).trim().to_string();
    let alias = |k: &str| TITLE_ALIASES.iter().find(|(name, _)| *name == k).map(|(_, icon)| *icon);
    titles.get(&full).copied().or_else(|| titles.get(&head).copied()).or_else(|| alias(&full)).or_else(|| alias(&head))
}

/// Dialog titles that differ from the caption of the command that opens them (the standard window titles), so those
/// dialogs carry their command's icon too.
const TITLE_ALIASES: &[(&str, IconId)] = &[
    // The shared server's own windows (end test pass, 4 Dec 2026): signing in and the planner's own password.
    ("sign in to sam server", IconId::Security),
    ("change password", IconId::Security),
    ("security profiles", IconId::Security),
    ("new project", IconId::FileNew),
    ("open project", IconId::FileOpen),
    ("add activity", IconId::Add),
    ("assign predecessors", IconId::AssignPredecessors),
    ("assign successors", IconId::AssignSuccessors),
    ("assign resource", IconId::AssignResources),
    ("assign resources by role", IconId::Roles),
    ("assign activity code", IconId::AssignCodes),
    ("assign activity codes", IconId::AssignCodes),
    ("assign roles", IconId::Roles),
    ("assign resources", IconId::AssignResources),
    ("assign step template", IconId::AssignSteps),
    ("edit relationship", IconId::Link),
    ("layouts", IconId::Layout),
    ("activity layouts", IconId::Layout),
    ("projects layouts", IconId::Layout),
    ("enterprise project structure (eps)", IconId::Eps),
    ("manage shared eps", IconId::Eps),
    ("project placement", IconId::Eps),
    ("organizational breakdown structure", IconId::Obs),
    ("report wizard", IconId::Reports),
    ("schedule options", IconId::Schedule),
    ("bar chart options", IconId::Bars),
    ("group and sort", IconId::GroupSort),
    ("sort", IconId::GroupSort),
    ("timescale", IconId::Timescale),
    ("table, font and row", IconId::TableFont),
    ("project issues", IconId::Issue),
    ("project thresholds", IconId::Threshold),
    ("images manager", IconId::Documents),
    ("revision history", IconId::History),
    ("print preview", IconId::PrintPreview),
    ("earned cost", IconId::EarnedCost),
    ("back up workspace", IconId::WorkspaceBackup),
    ("new workspace", IconId::WorkspaceNew),
    ("open workspace", IconId::WorkspaceOpen),
    ("workspace status, upgrade and restore", IconId::WorkspaceAdmin),
    ("select a portfolio", IconId::Portfolio),
    ("customize activity details", IconId::DetailsCustomize),
    ("customize project details", IconId::DetailsCustomize),
    ("project code definitions", IconId::CodesProject),
    ("resource code definitions", IconId::CodesResource),
    ("role code definitions", IconId::CodesRole),
    ("assignment code definitions", IconId::CodesAssignment),
    ("global calendar", IconId::Calendar),
    ("project calendar", IconId::Calendar),
    ("resource calendar", IconId::Calendar),
    ("calendar weekly hours", IconId::Calendar),
    ("calendar used by", IconId::Calendar),
    ("select financial period timescale", IconId::Calendar),
    ("select financial period range", IconId::Calendar),
    ("activity expense report", IconId::ReportCost),
    ("finance", IconId::Budget),
    ("sam sign-in", IconId::Security),
    ("directory (ldap) sign-in", IconId::Security),
    ("ldap sign-in", IconId::Security),
    ("sam scheduler help", IconId::HelpLocal),
    ("export revision", IconId::Export),
];

/// Whether a menu list (submenus included) holds an item whose command matches.
fn has(list: &[Entry], pick: impl Fn(Cmd) -> bool + Copy) -> bool {
    list.iter().any(|e| match *e {
        Entry::Item { cmd, .. } => pick(cmd),
        Entry::Menu(_, sub) => has(sub, pick),
        Entry::Separator => false,
    })
}

/// A toolbar button's icon.
pub fn for_tool(tool: &Tool) -> Option<IconId> {
    // A toolbar button is never a check-mark choice: the menu item of the same command may be, the button keeps its icon.
    command_icon(tool.cmd, tool.caption(), &[])
}

/// The icon of a command as `caption` shows it in `list` (the menu it sits in; empty for a toolbar). One command
/// can stand for several of the standard captions (File > Print, Print Preview and Page Setup; View > Bars, Time Scale and
/// Curtain), and each keeps its own icon. Choice items have none.
pub fn for_command(cmd: Cmd, caption: &str, list: &[Entry]) -> Option<IconId> {
    if is_choice(cmd) {
        return None;
    }
    command_icon(cmd, caption, list)
}

fn command_icon(cmd: Cmd, caption: &str, list: &[Entry]) -> Option<IconId> {
    use IconId as I;
    let caption = caption.trim_end_matches("...").trim_end_matches('…').trim();
    Some(match cmd {
        Cmd::Print => match caption {
            "Print Preview" => I::PrintPreview,
            "Page Setup" => I::PageSetup,
            _ => I::Print,
        },
        Cmd::GanttOptions => match caption {
            "Time Scale" => I::Timescale,
            "Curtain" | "Add Curtain" => I::Curtain,
            _ => I::Bars,
        },
        Cmd::BarsDialog => I::Bars,
        Cmd::TimeScaleDialog => I::Timescale,
        Cmd::TableFontRow => I::TableFont,
        Cmd::Columns => I::Columns,
        Cmd::Filters => I::Filter,
        // r19: the Group and Sort window, Bar Chart Options and Summarize > Open Projects became commands of their own (r17, r18).
        Cmd::GroupSort => I::GroupSort,
        Cmd::BarChartOptions => I::Bars,
        Cmd::SummarizeNow => I::Summarize,
        Cmd::Layouts => match caption {
            "Open" => I::LayoutOpen,
            "Columns" => I::Columns,
            "Filter By" | "Filters" => I::Filter,
            "Group and Sort by" | "Group and Sort" => I::GroupSort,
            "Table Font and Row" => I::TableFont,
            // View > Columns, Filter By and Group and Sort by each end in Customize...: the submenu's own choices say
            // which one this is (a const slice's address is not a reliable identity).
            "Customize" if has(list, |c| matches!(c, Cmd::ProjectsFilter(_))) => I::Filter,
            "Customize" if has(list, |c| matches!(c, Cmd::ProjectsGroup(_))) => I::GroupSort,
            "Customize" if list.len() == 1 || has(list, |c| matches!(c, Cmd::ProjectsColumns(_))) => I::Columns,
            _ => I::Layout,
        },
        Cmd::Go(Pane::Projects, _) => I::Projects,
        Cmd::Go(Pane::Activities, _) => I::Activities,
        Cmd::Go(Pane::Wbs, _) => I::Wbs,
        Cmd::Go(Pane::Resources, _) => I::Resources,
        Cmd::Finance(0) | Cmd::FinancialPeriodCalendars => I::CalendarFinancial,
        Cmd::CurtainsShown(_) => I::Curtain,
        Cmd::Finance(1) => I::FundingProject,
        Cmd::Finance(_) => I::Budget,
        Cmd::UsageProfile(true) => I::UsageProfileActivity,
        Cmd::UsageProfile(false) => I::UsageProfileResource,
        Cmd::ChartArrange(0) => I::ArrangeH,
        Cmd::ChartArrange(1) => I::ArrangeV,
        Cmd::ChartArrange(_) => I::Arrange,
        Cmd::ChartAlign(0) => I::AlignLeft,
        Cmd::ChartAlign(1) => I::AlignCenter,
        Cmd::ChartAlign(2) => I::AlignRight,
        Cmd::ChartAlign(_) => I::Align,
        Cmd::ChartTemplate(_) => I::ChartBox,
        Cmd::ScheduleView(i) => match i {
            0 => I::CsRelationshipType,
            1 => I::CsLogic,
            2 => I::CsNegativeLag,
            3 => I::CsPositiveLag,
            4 => I::CsLongLag,
            5 => I::CsHardConstraint,
            6 => I::CsSoftConstraint,
            7 => I::CsLargeFloat,
            8 => I::CsNegativeFloat,
            9 => I::CsLargeDuration,
            10 => I::CsProgressBeforeDd,
            11 => I::CsProgressAfterDd,
            12 => I::CsNoResourcesCost,
            13 => I::CsLate,
            14 => I::CsMissingBaseline,
            15 => I::CsDanglingStart,
            _ => I::CsDanglingFinish,
        },
        Cmd::WbsMove(m) => {
            use sam_domain::wbs::Move;
            match m {
                Move::Up => I::MoveUp,
                Move::Down => I::MoveDown,
                Move::Left => I::MoveLeft,
                Move::Right => I::MoveRight,
                Move::First => I::MoveFirst,
                Move::Last => I::MoveLast,
            }
        }
        Cmd::New => I::FileNew,
        Cmd::Open => I::FileOpen,
        Cmd::CloseAll => I::CloseAll,
        Cmd::Import => I::Import,
        Cmd::Export => I::Export,
        Cmd::SendProject => I::Send,
        Cmd::ImportCodesXer | Cmd::ImportCodesXml => I::ImportCodes,
        Cmd::ImportThresholdsXer => I::ImportThresholds,
        Cmd::ImportObsXer | Cmd::ImportObsXml => I::ImportObs,
        Cmd::ProjectPortfolios | Cmd::SelectProjectPortfolio => I::Portfolio,
        Cmd::Commit => I::Commit,
        Cmd::Refresh => I::Refresh,
        Cmd::ActivityReport => I::ReportActivity,
        Cmd::SourceReport => I::SourceReport,
        Cmd::ExportSource => I::ExportSource,
        Cmd::NewWorkspace => I::WorkspaceNew,
        Cmd::OpenWorkspace => I::WorkspaceOpen,
        Cmd::BackupWorkspace => I::WorkspaceBackup,
        Cmd::WorkspaceAdmin => I::WorkspaceAdmin,
        Cmd::OpenShared => I::OpenShared,
        Cmd::Share => I::ProjectAccess,
        // Sign Out is in the browser only, where there is no Exit.
        Cmd::Exit | Cmd::SignOut => I::Exit,
        Cmd::Undo => I::Undo,
        Cmd::UndoLastImport => I::Undo,
        Cmd::Redo => I::Redo,
        Cmd::CutActivities | Cmd::CutWbs | Cmd::CutProject => I::Cut,
        Cmd::CopyActivities | Cmd::CopyWbs | Cmd::CopyProject => I::Copy,
        Cmd::PasteActivities | Cmd::PasteWbs | Cmd::PasteProject => I::Paste,
        // Edit > Fill Down: the value copied down the selected rows, drawn with the rows-and-down-arrow
        // icon (an existing approved icon; no new artwork).
        Cmd::FillDown => I::MoveDown,
        Cmd::Add => I::Add,
        Cmd::Delete | Cmd::DeleteProject => I::Delete,
        Cmd::DissolveActivity => I::Dissolve,
        Cmd::RenumberActivities => I::Renumber,
        Cmd::AssignResources => I::AssignResources,
        Cmd::AssignRoles => I::Roles,
        Cmd::AssignActivityCodes => I::AssignCodes,
        Cmd::AssignPredecessors => I::AssignPredecessors,
        Cmd::AssignSuccessors => I::AssignSuccessors,
        Cmd::AssignStepTemplates => I::AssignSteps,
        Cmd::LinkActivities => I::Link,
        Cmd::UnlinkActivities => I::Unlink,
        Cmd::IndentActivities => I::MoveRight,
        Cmd::OutdentActivities => I::MoveLeft,
        Cmd::SelectAll => I::SelectAll,
        Cmd::Find => I::Find,
        Cmd::FindNext => I::FindNext,
        Cmd::Replace => I::Replace,
        Cmd::SelectByWbs => I::SelectByWbs,
        Cmd::SpellCheck => I::SpellCheck,
        Cmd::UserPreferences => I::UserPreferences,
        Cmd::MailSettings => I::MailSettings,
        Cmd::SaveLayout => I::LayoutSave,
        Cmd::SaveLayoutAs => I::LayoutSaveAs,
        Cmd::ShowTable => I::Table,
        Cmd::ShowGantt => I::Gantt,
        Cmd::NetworkView => I::Network,
        Cmd::VisualizerView => I::Visualizer,
        Cmd::HierarchyChart => I::Hierarchy,
        Cmd::UsageSpreadsheet => I::UsageSpreadsheet,
        Cmd::ShowTop(_) | Cmd::ShowBottom(crate::menus::BottomPane::ActivityUsage | crate::menus::BottomPane::ResourceUsage) => I::UsageSpreadsheet,
        Cmd::ShowBottom(crate::menus::BottomPane::ActivityProfile) => I::UsageProfileActivity,
        Cmd::ShowBottom(crate::menus::BottomPane::ResourceProfile) => I::UsageProfileResource,
        Cmd::ShowBottom(crate::menus::BottomPane::ActivityTable) => I::Table,
        Cmd::ShowBottom(crate::menus::BottomPane::Gantt) => I::Gantt,
        Cmd::AdditionalActivities => I::Activities,
        Cmd::LaunchDocument => I::Documents,
        Cmd::CustomizeDetails => I::DetailsCustomize,
        Cmd::ProgressSpotlight => I::Spotlight,
        Cmd::ProgressLine => I::UpdateProgress,
        Cmd::AutoReorganize => I::GroupSort,
        Cmd::ExportToExcel => I::Export,
        Cmd::StoredImages => I::Documents,
        Cmd::PrintSetup => I::PageSetup,
        Cmd::PageSetup => I::PageSetup,
        Cmd::PrintPreview => I::PrintPreview,
        Cmd::ProjectExpenses => I::ReportCost,
        Cmd::ExternalApplications => I::ExchangeTemplates,
        Cmd::TabGroupHorizontal => I::TabGroupH,
        Cmd::TabGroupVertical => I::TabGroupV,
        Cmd::TabGroupMerge => I::TabMerge,
        Cmd::TileHorizontally => I::TileH,
        Cmd::TileVertically => I::TileV,
        Cmd::LineNumbers => I::LineNumbers,
        Cmd::ScheduleViewThresholds => I::CsThresholds,
        Cmd::NetworkOptions => I::NetworkOptions,
        Cmd::HideDetails => I::DetailsHide,
        Cmd::ShowDetails | Cmd::ToggleDetails | Cmd::ActivityDetails => I::Details,
        Cmd::ShowTraceLogic => I::TraceLogic,
        Cmd::CriticalPaths(_) | Cmd::MorePaths | Cmd::FewerPaths | Cmd::SelectPaths | Cmd::CriticalGroupSort => I::TraceLogic,
        Cmd::ChartCustomize => I::ChartCustomize,
        Cmd::ChartFontColors => I::Palette,
        Cmd::ToggleHints => I::Hint,
        Cmd::ToggleStatusBar => I::StatusBar,
        Cmd::ZoomIn => I::ZoomIn,
        Cmd::ZoomOut => I::ZoomOut,
        Cmd::ZoomFit => I::ZoomFit,
        Cmd::ExpandAll | Cmd::ExpandTree => I::ExpandAll,
        Cmd::CollapseAll | Cmd::CollapseTree => I::CollapseAll,
        Cmd::CollapseTo | Cmd::CollapseTreeTo => I::CollapseTo,
        Cmd::TextSizeUp => I::TextLarger,
        Cmd::TextSizeDown => I::TextSmaller,
        Cmd::TextSizeStandard => I::TextStandard,
        Cmd::HighContrast => I::Contrast,
        Cmd::Language(_) => return None,
        Cmd::ResetToolbars => I::ToolbarsReset,
        Cmd::AssignmentsWindow => I::Assignments,
        Cmd::AssignBaselines => I::BaselineAssign,
        Cmd::MaintainBaselines => I::BaselineMaintain,
        Cmd::Issues => I::Issue,
        Cmd::Risks => I::Risk,
        Cmd::Thresholds => I::Threshold,
        Cmd::WorkProducts => I::Documents,
        // Tools > Approvals: timesheets take the calendar (hours by date), status updates the Update
        // Progress mark.
        Cmd::Timesheets => I::Calendar,
        Cmd::StatusUpdates => I::UpdateProgress,
        Cmd::SetDefaultProject => I::ProjectDefault,
        Cmd::BaselineComparison => I::BaselineCompare,
        Cmd::PerformanceInputs => I::PerformanceInputs,
        Cmd::EarnedCost => I::EarnedCost,
        Cmd::Eps => I::Eps,
        Cmd::Tracking | Cmd::TrackingView => I::Tracking,
        Cmd::Roles => I::Roles,
        Cmd::ResourcesByRole => I::Roles,
        Cmd::EnterpriseObs => I::Obs,
        Cmd::ResourceCodes => I::CodesResource,
        Cmd::ProjectCodes => I::CodesProject,
        Cmd::ActivityCodes => I::CodesActivity,
        Cmd::CompanyCodes => I::CodesGlobal,
        Cmd::RoleCodes => I::CodesRole,
        Cmd::AssignmentCodes => I::CodesAssignment,
        Cmd::UserDefinedFields => I::Udf,
        Cmd::Calendars => I::Calendar,
        Cmd::CompanyCalendars => I::CalendarCompany,
        Cmd::ResourceShifts => I::Shifts,
        Cmd::StepTemplates => I::Steps,
        Cmd::CostAccounts => I::CostAccounts,
        Cmd::FundingDictionary => I::Funding,
        Cmd::ResourceCurves => I::Curves,
        Cmd::ExpenseReport => I::ReportCost,
        Cmd::Schedule => I::Schedule,
        Cmd::CheckSchedule => I::CheckSchedule,
        Cmd::ProjectChecker => I::ProjectChecker,
        Cmd::LevelResources => I::Level,
        Cmd::GlobalChange | Cmd::GlobalNames => I::GlobalChange,
        Cmd::GlobalChangeFile => I::GlobalChangeSpec,
        Cmd::GlobalChangeRules => I::GlobalChangeRules,
        Cmd::Reflections => I::Reflection,
        Cmd::ApplyActuals => I::ApplyActuals,
        Cmd::UpdateProgress => I::UpdateProgress,
        Cmd::Summarize | Cmd::DeleteSummaries | Cmd::SummarizeAll => I::Summarize,
        Cmd::TopDown => I::TopDown,
        Cmd::RecalculateAssignmentCosts => I::RecalcCosts,
        Cmd::IssueNavigator => I::IssueNavigator,
        Cmd::MonitorThresholds => I::ThresholdMonitor,
        Cmd::ScheduleComparison => I::ScheduleCompare,
        Cmd::CircularRelationships => I::Unlink,
        Cmd::TraceDrivingPath => I::TraceLogic,
        Cmd::WindowAnalysis | Cmd::WindowAnalysisExport => I::ScheduleCompare,
        Cmd::ConnectAiAgent => I::Network,
        // 0.4: the nearest icons of the set (the frames' pulse, clock, box and grid glyphs are not in it).
        Cmd::ScheduleHealth => I::CheckSchedule,
        Cmd::TimeImpact => I::ScheduleCompare,
        Cmd::ScheduleReports => I::Reports,
        Cmd::SubmissionPack => I::Send,
        Cmd::ExportProgressSheet => I::Export,
        Cmd::ImportProgressSheet => I::Import,
        Cmd::ProgressLinks => I::Send,
        Cmd::JobServices => I::Jobs,
        // Batch Reports is a Reports window family command (no icon of its own captured): the Reports icon.
        Cmd::Reports | Cmd::ReportsView | Cmd::BatchReports => I::Reports,
        Cmd::Website => I::PublishWeb,
        Cmd::AdminPreferences => I::AdminPreferences,
        // A WBS category value is one of the WBS Category values defined in Admin Categories.
        Cmd::AdminCategories | Cmd::WbsCategory => I::AdminCategories,
        Cmd::Currencies => I::Currencies,
        Cmd::UnitsOfMeasure => I::Units,
        Cmd::ManageAccounts => I::Accounts,
        Cmd::GlobalSecurity => I::Security,
        Cmd::ExchangeTemplates => I::ExchangeTemplates,
        Cmd::ProjectAccess => I::ProjectAccess,
        // EPPM Connections holds the EPPM server and database connection settings, beside Database Connection Settings.
        Cmd::DatabaseConnectionSettings | Cmd::EppmConnections => I::DbSettings,
        Cmd::OpenCompatDatabase | Cmd::BringDatabase => I::DbOpen,
        Cmd::ProjectCopyDelete => I::ProjectCopy,
        Cmd::WorkOffline => I::Offline,
        Cmd::RevisionHistory => I::History,
        Cmd::HelpContents => I::HelpLocal,
        Cmd::WhatsNew => I::WhatsNew,
        Cmd::OnlineHelp => I::HelpOnline,
        Cmd::About => I::About,
        Cmd::ReportProblem => I::Send,
        Cmd::OpenSelectedProject => I::ProjectOpen,
        Cmd::MergeDeleteWbs => I::WbsMerge,
        Cmd::WbsEarnedValue => I::EarnedValue,
        Cmd::RelationshipLines => I::RelationshipLines,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{BARS, CONTEXT_MENUS, MAIN_MENU};

    fn walk(list: &'static [Entry], place: &str, missing: &mut Vec<String>, seen: &mut usize) {
        for entry in list {
            match *entry {
                Entry::Item { caption, cmd, .. } => {
                    *seen += 1;
                    if !is_choice(cmd) && for_command(cmd, caption, list).is_none() {
                        missing.push(format!("{place} > {caption} ({cmd:?})"));
                    }
                }
                Entry::Menu(caption, sub) => walk(sub, &format!("{place} > {caption}"), missing, seen),
                Entry::Separator => {}
            }
        }
    }

    /// Replaces the old glyph test: every toolbar button and every menu and right-click command has its icon
    /// (choice and toggle items keep their check marks), so no button falls back to a letter.
    #[test]
    fn every_toolbar_button_and_menu_command_has_an_icon() {
        let mut missing = Vec::new();
        let mut seen = 0;
        for (caption, list) in MAIN_MENU {
            walk(list, caption, &mut missing, &mut seen);
        }
        for (place, list) in CONTEXT_MENUS {
            walk(list, place, &mut missing, &mut seen);
        }
        for list in [menus::ACTIVITY_GROUP_CONTEXT, menus::ACTIVITY_BLANK_CONTEXT, menus::VIEW_LAYOUT_CONTEXT, menus::VIEW_BOTTOM_CONTEXT,
            menus::VIEW_TOP_CONTEXT, menus::PROJECT_BLANK_NO_SELECTION_CONTEXT, menus::WBS_CONTEXT, menus::PROJECT_CHART_CONTEXT,
            menus::WBS_CHART_CONTEXT, menus::PROJECT_TOP_CONTEXT, menus::PROJECT_BOTTOM_CONTEXT, menus::WBS_OPTIONS_CONTEXT]
        {
            walk(list, "context", &mut missing, &mut seen);
        }
        for bar in BARS {
            for tool in bar.tools {
                seen += 1;
                if for_tool(tool).is_none() {
                    missing.push(format!("{} toolbar > {}", bar.name, tool.label));
                }
            }
        }
        assert!(seen > 380, "walked {seen} entries");
        assert!(missing.is_empty(), "no icon for {missing:#?}");
    }

    /// One command, several captions: each keeps its own icon, and View's Customize items follow their submenu.
    #[test]
    fn captions_of_one_command_keep_their_own_icons() {
        assert_eq!(for_command(Cmd::Print, "Print Preview", &[]), Some(IconId::PrintPreview));
        assert_eq!(for_command(Cmd::Print, "Page Setup...", &[]), Some(IconId::PageSetup));
        assert_eq!(for_command(Cmd::Print, "Print...", &[]), Some(IconId::Print));
        assert_eq!(for_command(Cmd::GanttOptions, "Time Scale...", &[]), Some(IconId::Timescale));
        assert_eq!(for_command(Cmd::Filters, "Customize...", menus::VIEW_FILTER_BY), Some(IconId::Filter));
        assert_eq!(for_command(Cmd::Columns, "Customize...", menus::VIEW_COLUMNS), Some(IconId::Columns));
        assert_eq!(for_command(Cmd::ToggleToolbar(0), "Project", &[]), None);
    }

    /// The generated data stays inside the 24-unit grid, and every filled polygon is convex (egui fills convex paths).
    #[test]
    fn icon_shapes_are_on_the_grid_and_fills_are_convex() {
        assert_eq!(IconId::ALL.len(), data::SHAPES.len());
        for icon in IconId::ALL {
            let shapes = data::SHAPES[icon as usize];
            assert!(!shapes.is_empty(), "{}", icon.name());
            for shape in shapes {
                let pts: Vec<[f32; 2]> = match *shape {
                    S::Rect { x, y, w, h, .. } => vec![[x, y], [x + w, y + h]],
                    S::Circle { cx, cy, r, .. } => vec![[cx - r, cy - r], [cx + r, cy + r]],
                    S::Ellipse { cx, cy, rx, ry, .. } => vec![[cx - rx, cy - ry], [cx + rx, cy + ry]],
                    S::Poly { pts, fill, .. } => {
                        if fill != T::None {
                            let n = pts.len();
                            let turns: Vec<f32> = (0..n).map(|i| {
                                let (a, b, c) = (pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
                                (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
                            }).filter(|z| z.abs() > 1e-4).collect();
                            assert!(turns.iter().all(|z| *z > 0.) || turns.iter().all(|z| *z < 0.), "{} has a concave fill", icon.name());
                        }
                        pts.to_vec()
                    }
                    S::Line { pts, .. } => pts.to_vec(),
                };
                assert!(pts.iter().all(|p| (-1.0..=25.0).contains(&p[0]) && (-1.0..=25.0).contains(&p[1])), "{} leaves the grid", icon.name());
            }
        }
    }
}
