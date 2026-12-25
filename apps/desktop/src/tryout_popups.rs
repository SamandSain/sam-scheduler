//! "way too plain you need more nicer buttons and gui... really makes them want to click not just an after thought") and
//! main one on the blue gradient, under a navy header with SAM's mark.
//!
//! - The strip under the menu bar: "Try-out · your work is kept in this browser", Install for free, Subscribe.
//! - Make it yours: the first time the person opens their own file or makes a new project.
//! - Save your project: when they press Save (Commit, F10).
//! - "<what> comes with the app" offers the free installation.
//! - "<what> comes with a subscription": something only a subscription has (shared projects, sharing, sign-in).
//!
//! Install for free opens SAM's GitHub page and,
//! once the person has their own project, downloads it as an XER the installed SAM opens. Subscribe and See plans open
//! the plans page. Nothing here blocks the work: every pop-up closes.
pub(crate) const INSTALL_URL: &str = "https://github.com/SamandSain/sam-scheduler";
pub(crate) const PLANS_URL: &str = "https://cloud.samandsain.com/plans";


/// The words of each pop-up, kept apart from the drawing so they read as one list (and the tests read them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    pub title: String,
    pub lead: &'static str,
    pub actions: Vec<(Action, &'static str, &'static str)>,
    pub dismiss: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Install,
    Subscribe,
    Plans,
}

/// The words for a pop-up: `OwnProject`, `Save`, or a locked feature named by `what` ("Opening a shared project").
pub(crate) fn words(kind: Kind<'_>) -> Words {
    match kind {
        Kind::OwnProject => Words {
            title: "Make it yours".into(),
            lead: "Keep this project on your computer, or share it with your team.",
            actions: vec![
                (Action::Install, "Install for free", "Windows and Mac. Your project comes along."),
                (Action::Subscribe, "Subscribe", "Your whole team on one schedule."),
            ],
            dismiss: "Keep working in the browser",
        },
        Kind::Save => Words {
            title: "Save your project".into(),
            lead: "Take it with you. It stays in this browser too.",
            actions: vec![
                (Action::Install, "Install for free", "Windows and Mac. Your project downloads with it."),
                (Action::Subscribe, "Subscribe", "Bring it into your team's own server."),
            ],
            dismiss: "Not now",
        },
        Kind::App(what) if what == crate::tryout::AGENT => Words {
            title: "Connect an AI agent".into(),
            lead: "Connecting an AI agent comes with the free app or your team's cloud.",
            actions: vec![
                (Action::Install, "Install for free", "Use an agent on your computer."),
                (Action::Plans, "See plans", "Connect an app to your team's cloud."),
            ],
            dismiss: "Close",
        },
        Kind::App(what) => Words {
            title: format!("{what} comes with the app"),
            lead: "Install SAM to use this feature on your computer.",
            actions: vec![(Action::Install, "Install for free", "Windows and Mac, free.")],
            dismiss: "Close",
        },
        Kind::Locked(what) => Words {
            title: format!("{what} comes with a subscription"),
            lead: "A subscription gives your team one shared place for its schedules, lists and settings.",
            actions: vec![(Action::Plans, "See plans", "From CA$19 a month.")],
            dismiss: "Close",
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind<'a> {
    OwnProject,
    Save,
    Locked(&'a str),
    App(&'a str),
}

/// A file name for the person's project: its ID with anything a file name cannot hold made a dash.
pub(crate) fn project_file_name(project_id: &str) -> String {
    let stem: String = project_id
.trim()
.chars()
.map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '-' })
.collect();
    let stem = stem.trim_matches(['.', ' ']).to_owned();
    format!("{}.xer", if stem.is_empty() { "My project".to_owned() } else { stem })
}

use crate::lang::{told, tr};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{show, strip};

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use crate::app::App;
    use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2, epaint::Mesh};
    use std::path::PathBuf;

    const NAVY: Color32 = Color32::from_rgb(0x0f, 0x27, 0x42);
    const NAVY_STRIP_END: Color32 = Color32::from_rgb(0x17, 0x40, 0x6a);
    const NAVY_HEADER_END: Color32 = Color32::from_rgb(0x1f, 0x5f, 0x9a);
    const STRIP_TEXT: Color32 = Color32::from_rgb(0xe7, 0xee, 0xf6);
    const LEAD: Color32 = Color32::from_rgb(0xcf, 0xe0, 0xf0);
    const INK: Color32 = Color32::from_rgb(0x16, 0x23, 0x3a);
    const MUTED: Color32 = Color32::from_rgb(0x4b, 0x56, 0x67);
    const MAIN_TOP: Color32 = Color32::from_rgb(0x2f, 0x86, 0xc8);
    const MAIN_BOTTOM: Color32 = Color32::from_rgb(0x1a, 0x5a, 0x95);
    const MAIN_BORDER: Color32 = Color32::from_rgb(0x2a, 0x76, 0xb4);
    const SECOND_BORDER: Color32 = Color32::from_rgb(0xa9, 0xc8, 0xe2);
    const SECOND_TILE: Color32 = Color32::from_rgb(0xe8, 0xf2, 0xfb);
    const SECOND_ICON: Color32 = Color32::from_rgb(0x1a, 0x5a, 0x95);
    const MINI_TOP: Color32 = Color32::from_rgb(0x3b, 0x8f, 0xd0);
    const MINI_BOTTOM: Color32 = Color32::from_rgb(0x1f, 0x5f, 0x9a);
    const MINI_BORDER: Color32 = Color32::from_rgb(0x6c, 0xb2, 0xe6);

    const WIDTH: f32 = 460.;

    // ------------------------------------------------------------------------------------------------ painting

    /// A rounded rectangle filled with a two-colour gradient (top to bottom, or left to right), one corner radius per corner
    /// (nw, ne, se, sw). The outline is walked corner by corner and filled as a fan from the centre (the shape is convex).
    fn gradient(painter: &egui::Painter, rect: Rect, radii: [f32; 4], from: Color32, to: Color32, horizontal: bool) {
        let mut outline: Vec<Pos2> = Vec::new();
        let corners = [
            (Pos2::new(rect.left() + radii[0], rect.top() + radii[0]), radii[0], 180.0_f32),
            (Pos2::new(rect.right() - radii[1], rect.top() + radii[1]), radii[1], 270.0),
            (Pos2::new(rect.right() - radii[2], rect.bottom() - radii[2]), radii[2], 0.0),
            (Pos2::new(rect.left() + radii[3], rect.bottom() - radii[3]), radii[3], 90.0),
        ];
        for (centre, radius, start) in corners {
            if radius <= 0. {
                outline.push(centre);
                continue;
            }
            for step in 0..=8 {
                let angle = (start + 90. * step as f32 / 8.).to_radians();
                outline.push(centre + Vec2::new(angle.cos(), angle.sin()) * radius);
            }
        }
        let colour = |p: Pos2| {
            let t = if horizontal { (p.x - rect.left()) / rect.width().max(1.) } else { (p.y - rect.top()) / rect.height().max(1.) };
            lerp(from, to, t.clamp(0., 1.))
        };
        let mut mesh = Mesh::default();
        let centre = rect.center();
        mesh.colored_vertex(centre, colour(centre));
        for p in &outline {
            mesh.colored_vertex(*p, colour(*p));
        }
        let n = outline.len() as u32;
        for i in 0..n {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
        let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgba_unmultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
    }

    fn shadow(painter: &egui::Painter, rect: Rect, radius: u8, offset: i8, blur: u8, colour: Color32) {
        let shadow = egui::epaint::Shadow { offset: [0, offset], blur, spread: 0, color: colour };
        painter.add(shadow.as_shape(rect, CornerRadius::same(radius)));
    }

    /// The small drawn icons on the action tiles: a download into a tray (install), two people (subscribe), a price tag
    /// (plans). Drawn with lines so they need no font.
    fn paint_icon(painter: &egui::Painter, rect: Rect, action: Action, colour: Color32) {
        let c = rect.center();
        let s = rect.width() / 2.;
        let line = Stroke::new(1.8, colour);
        match action {
            Action::Install => {
                painter.line_segment([c + Vec2::new(0., -s * 0.75), c + Vec2::new(0., s * 0.25)], line);
                painter.line_segment([c + Vec2::new(-s * 0.4, -s * 0.12), c + Vec2::new(0., s * 0.28)], line);
                painter.line_segment([c + Vec2::new(s * 0.4, -s * 0.12), c + Vec2::new(0., s * 0.28)], line);
                painter.line_segment([c + Vec2::new(-s * 0.75, s * 0.35), c + Vec2::new(-s * 0.75, s * 0.75)], line);
                painter.line_segment([c + Vec2::new(-s * 0.75, s * 0.75), c + Vec2::new(s * 0.75, s * 0.75)], line);
                painter.line_segment([c + Vec2::new(s * 0.75, s * 0.75), c + Vec2::new(s * 0.75, s * 0.35)], line);
            }
            Action::Subscribe => {
                // Two people: a head and the curve of the shoulders each, the second one behind and to the right.
                let person = |x: f32, y: f32, size: f32| {
                    painter.circle_stroke(c + Vec2::new(x, y - size * 0.62), size * 0.36, line);
                    let shoulders: Vec<Pos2> = (0..=12)
.map(|i| {
                            let a = std::f32::consts::PI * (1. + i as f32 / 12.);
                            c + Vec2::new(x + a.cos() * size * 0.62, y + size * 0.62 + a.sin() * size * 0.55)
                        })
.collect();
                    painter.add(egui::Shape::line(shoulders, line));
                };
                person(s * 0.36, -s * 0.12, s * 0.62);
                person(-s * 0.22, s * 0.05, s * 0.78);
            }
            Action::Plans => {
                let tag = Rect::from_min_max(c + Vec2::new(-s * 0.7, -s * 0.55), c + Vec2::new(s * 0.7, s * 0.55));
                painter.rect_stroke(tag, CornerRadius::same(4), line, egui::StrokeKind::Middle);
                painter.circle_filled(c + Vec2::new(-s * 0.38, 0.), s * 0.12, colour);
                painter.line_segment([c + Vec2::new(-s * 0.08, -s * 0.18), c + Vec2::new(s * 0.45, -s * 0.18)], line);
                painter.line_segment([c + Vec2::new(-s * 0.08, s * 0.18), c + Vec2::new(s * 0.3, s * 0.18)], line);
            }
        }
    }

    /// One action button: icon tile, a bold caption and a second line. The main one sits on the blue gradient.
    fn action_button(ui: &mut egui::Ui, main: bool, action: Action, caption: &str, line: &str) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.), Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        let hovered = response.hovered();
        let radius = 10.;
        if main {
            shadow(painter, rect, 10, 6, 16, Color32::from_rgba_unmultiplied(26, 90, 149, if hovered { 120 } else { 90 }));
            let (top, bottom) = if hovered { (lerp(MAIN_TOP, Color32::WHITE, 0.1), MAIN_BOTTOM) } else { (MAIN_TOP, MAIN_BOTTOM) };
            gradient(painter, rect, [radius; 4], top, bottom, false);
            painter.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1., MAIN_BORDER), egui::StrokeKind::Inside);
        } else {
            shadow(painter, rect, 10, 2, 8, Color32::from_rgba_unmultiplied(22, 35, 58, 20));
            painter.rect_filled(rect, CornerRadius::same(10), if hovered { Color32::from_rgb(0xf4, 0xf9, 0xfd) } else { Color32::WHITE });
            painter.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.5, if hovered { MAIN_BORDER } else { SECOND_BORDER }), egui::StrokeKind::Inside);
        }
        let tile = Rect::from_center_size(Pos2::new(rect.left() + 18. + 19., rect.center().y), Vec2::splat(38.));
        painter.rect_filled(tile, CornerRadius::same(9), if main { Color32::from_rgba_unmultiplied(255, 255, 255, 40) } else { SECOND_TILE });
        paint_icon(painter, tile.shrink(9.), action, if main { Color32::WHITE } else { SECOND_ICON });
        let text = if main { Color32::WHITE } else { INK };
        let x = tile.right() + 14.;
        painter.text(Pos2::new(x, rect.center().y - 2.), Align2::LEFT_BOTTOM, crate::lang::tr(caption), crate::theme::semibold(16.), text);
        painter.text(Pos2::new(x, rect.center().y + 2.), Align2::LEFT_TOP, crate::lang::tr(line), FontId::proportional(12.5), text.gamma_multiply(0.85));
        response
    }

    /// A small strip button: Install for free (the blue gradient) or Subscribe (a light outline on the navy).
    fn mini_button(ui: &mut egui::Ui, main: bool, caption: &str) -> egui::Response {
        let font = crate::theme::semibold(13.);
        let galley = ui.painter().layout_no_wrap(crate::lang::tr(caption).to_owned(), font, Color32::WHITE);
        let icon = if main { 16. } else { 0. };
        let size = Vec2::new(galley.size().x + 26. + icon, 26.);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        let hovered = response.hovered();
        if main {
            shadow(painter, rect, 7, 2, 6, Color32::from_black_alpha(70));
            let top = if hovered { lerp(MINI_TOP, Color32::WHITE, 0.12) } else { MINI_TOP };
            gradient(painter, rect, [7.; 4], top, MINI_BOTTOM, false);
            painter.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1., MINI_BORDER), egui::StrokeKind::Inside);
            paint_icon(painter, Rect::from_center_size(Pos2::new(rect.left() + 18., rect.center().y), Vec2::splat(13.)), Action::Install, Color32::WHITE);
        } else {
            painter.rect_filled(rect, CornerRadius::same(7), Color32::from_white_alpha(if hovered { 36 } else { 20 }));
            painter.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1., Color32::from_white_alpha(115)), egui::StrokeKind::Inside);
        }
        painter.galley(Pos2::new(rect.left() + 13. + icon, rect.center().y - galley.size().y / 2.), galley, Color32::WHITE);
        response
    }

    // ------------------------------------------------------------------------------------------------ the strip and pop-ups

    /// The strip under the menu bar, in the try-out only.
    pub(crate) fn strip(ui: &mut egui::Ui, app: &mut App, ctx: &egui::Context) {
        egui::Panel::top("tryout-strip").exact_size(34.).frame(egui::Frame::NONE).show(ui, |ui| {
            let rect = ui.max_rect();
            gradient(ui.painter(), rect, [0.; 4], NAVY, NAVY_STRIP_END, true);
            ui.add_space(4.);
            ui.horizontal_centered(|ui| {
                ui.add_space(12.);
                ui.label(egui::RichText::new(tr("Try-out · your work is kept in this browser")).color(STRIP_TEXT).font(crate::theme::semibold(13.)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.);
                    if mini_button(ui, false, "Subscribe").clicked() {
                        act(app, ctx, Action::Subscribe);
                    }
                    ui.add_space(6.);
                    if mini_button(ui, true, "Install for free").clicked() {
                        act(app, ctx, Action::Install);
                    }
                });
            });
        });
    }

    /// The pop-up the try-out asked for, if any (`tryout::popup`).
    pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
        let Some(popup) = crate::tryout::popup() else { return };
        let words = match &popup {
            crate::tryout::Popup::OwnProject => words(Kind::OwnProject),
            crate::tryout::Popup::Save => words(Kind::Save),
            crate::tryout::Popup::Locked(what) => words(crate::tryout::locked_kind(what)),
        };
        let mut chosen: Option<Action> = None;
        let mut dismissed = false;
        let card = egui::Frame::NONE.fill(Color32::WHITE).corner_radius(CornerRadius::same(14)).shadow(egui::epaint::Shadow {
            offset: [0, 24],
            blur: 60,
            spread: 0,
            color: Color32::from_black_alpha(115),
        });
        let modal = egui::Modal::new(egui::Id::new("sam-tryout-popup")).frame(card).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::new(0., 0.);
            // The navy header with SAM's mark, the title and the lead line.
            let title_galley = ui.painter().layout(words.title.clone(), crate::theme::semibold(19.), Color32::WHITE, WIDTH - 110.);
            let lead_galley = ui.painter().layout(words.lead.to_owned(), FontId::proportional(13.5), LEAD, WIDTH - 110.);
            let height = (title_galley.size().y + lead_galley.size().y + 44.).max(86.);
            let (header, _) = ui.allocate_exact_size(Vec2::new(WIDTH, height), Sense::hover());
            let painter = ui.painter();
            gradient(painter, header, [14., 14., 0., 0.], NAVY, NAVY_HEADER_END, true);
            let mark = Rect::from_min_size(Pos2::new(header.left() + 22., header.center().y - 24.), Vec2::splat(48.));
            painter.rect_filled(mark, CornerRadius::same(12), Color32::from_white_alpha(28));
            crate::icons::paint(painter, mark.shrink(7.), crate::icons::IconId::AppMark, true);
            let text_x = mark.right() + 16.;
            let top = header.center().y - (title_galley.size().y + 4. + lead_galley.size().y) / 2.;
            let title_height = title_galley.size().y;
            painter.galley(Pos2::new(text_x, top), title_galley, Color32::WHITE);
            painter.galley(Pos2::new(text_x, top + title_height + 4.), lead_galley, LEAD);
            // The actions.
            egui::Frame::NONE.inner_margin(egui::Margin { left: 22, right: 22, top: 20, bottom: 8 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0., 12.);
                for (index, (action, caption, line)) in words.actions.iter().enumerate() {
                    if action_button(ui, index == 0, *action, caption, line).clicked() {
                        chosen = Some(*action);
                    }
                }
            });
            // The way out, as a plain underlined line.
            ui.vertical_centered(|ui| {
                ui.add_space(4.);
                let link = ui.add(egui::Label::new(egui::RichText::new(told(words.dismiss)).color(MUTED).underline().size(13.5)).sense(Sense::click()));
                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    dismissed = true;
                }
                ui.add_space(16.);
            });
        });
        if let Some(action) = chosen {
            crate::tryout::dismiss_popup();
            act(app, ctx, action);
        } else if dismissed || modal.should_close() {
            crate::tryout::dismiss_popup();
        }
    }

    /// What an action does: Install downloads the person's own project (once they have one) and opens the GitHub page;
    /// Subscribe and See plans open the plans page.
    fn act(app: &mut App, ctx: &egui::Context, action: Action) {
        match action {
            Action::Install => {
                if crate::tryout::own_started() {
                    match download_project(app) {
                        Ok(name) => app.report(Ok(format!("{name} was downloaded. Install SAM free from the page that opened, then open the file with File > Import."))),
                        Err(error) => app.report(Err(format!("Your project could not be downloaded: {error}"))),
                    }
                }
                ctx.open_url(egui::OpenUrl::new_tab(INSTALL_URL));
            }
            Action::Subscribe | Action::Plans => ctx.open_url(egui::OpenUrl::new_tab(PLANS_URL)),
        }
    }

    /// The open project as an XER file the installed SAM opens (its inputs; Schedule calculates it again there).
    fn download_project(app: &mut App) -> Result<String, String> {
        let session = app.session.as_ref().ok_or("No project is open.")?;
        let name = project_file_name(&session.document().input.project.id);
        let path = PathBuf::from(&name);
        let version = session.default_xer_version();
        let mode = sam_commands::xer_export::Mode::Inputs;
        // A project made with File > New has no source file: its export needs a date and a currency, as the Export
        // window fills them (today's date and the base currency). An imported project takes both from its file.
        let (date, currency) = if session.document().source_xer.is_none() {
            (crate::date_picker::local_today().format("%Y-%m-%d").to_string(), crate::rate_display::base_currency())
        } else {
            (String::new(), String::new())
        };
        let preview = session.preview_xer_export_version(&path, &date, &currency, None, mode, version)?;
        let (_, bytes) = session.commit_xer_export_version_bytes(&path, &date, &currency, None, mode, version, &preview.approval_sha256)?;
        crate::files::write_new(&path, &bytes)?;
        Ok(name)
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pop_ups_offer_the_action_that_opens_each_feature() {
        let own = words(Kind::OwnProject);
        assert_eq!(own.title, "Make it yours");
        assert_eq!(own.actions.iter().map(|(_, c, _)| *c).collect::<Vec<_>>(), ["Install for free", "Subscribe"]);
        assert_eq!(own.dismiss, "Keep working in the browser");
        let save = words(Kind::Save);
        assert_eq!(save.title, "Save your project");
        assert_eq!(save.dismiss, "Not now");
        let locked = words(Kind::Locked("Opening a shared project"));
        assert_eq!(locked.title, "Opening a shared project comes with a subscription");
        assert_eq!(locked.actions[0].0, Action::Plans);
        let agent = words(crate::tryout::locked_kind(crate::tryout::AGENT));
        assert_eq!(agent.title, "Connect an AI agent");
        assert_eq!(agent.lead, "Connecting an AI agent comes with the free app or your team's cloud.");
        assert_eq!(agent.actions, vec![
            (Action::Install, "Install for free", "Use an agent on your computer."),
            (Action::Plans, "See plans", "Connect an app to your team's cloud."),
        ]);
    }

    #[test]
    fn the_downloaded_file_is_named_after_the_project() {
        assert_eq!(project_file_name("MGCC"), "MGCC.xer");
        assert_eq!(project_file_name("BEW/1000"), "BEW-1000.xer");
        assert_eq!(project_file_name("  "), "My project.xer");
        assert_eq!(project_file_name("a:b?"), "a-b-.xer");
    }
}
