//! "way too plain you need more nicer buttons and gui... really makes them want to click not just an after thought") and
//! main one on the blue gradient, under a navy header with SAM's mark.
//!
//! our main goal"): it stands first and largest wherever the cloud has what the person wants, says what it brings and what it costs, and
//! the person's own schedule comes along (`tryout::leave_for_the_cloud`). The free ways stand under it, in plain sight.
//!
//! - The strip at the very top, over the menu bar: over a sample "Open your own file" comes first, over the person's own project "Save to SAM Cloud".
//! - Save your project: when they press Save (Commit, F10), and in place of every download (an export, a PDF, a report): SAM Cloud, or
//!   the app, which their project comes along with. Opening, changing and calculating stay free, as often as somebody likes; what leaves
//!   the browser leaves it with one of the two.
//! - Open another project?: before one takes the place of their own, which only this browser keeps: the same two ways first.
//! - "<what> comes with SAM Cloud", "... with the full SAM" (the cloud or the app) and "... with the app" (only there).
//!
//! Install for free downloads their project in the file it came as and opens the website's page, which starts the installer for their
//! main GitHub page, his word of 18 Dec, stays where the other buttons lead). SAM itself asks nobody anything. The cloud's button
//! opens the plans page. Every pop-up closes, and none comes by itself.
pub(crate) const INSTALL_URL: &str = "https://samandsain.com/sam-scheduler#install";
pub(crate) const PLANS_URL: &str = "https://cloud.samandsain.com/plans";
/// At the end of that address: a schedule comes along (portal: components/Brought.tsx waits for it).
pub(crate) const WITH_SCHEDULE: &str = "#with-schedule";


/// The words of each pop-up, kept apart from the drawing so they read as one list (and the tests read them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    pub title: String,
    pub lead: &'static str,
    pub actions: Vec<(Action, &'static str, String)>,
    pub dismiss: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Opens what waits, without keeping the open project.
    Open,
    /// The installer's page; the person's own project downloads with it.
    Install,
    /// The same for whatever project is open; and the same, then opens what waits.
    TakeHome,
    TakeHomeAndOpen,
    /// Opens the plans page; the person's own project comes along.
    Cloud,
}

/// What SAM Cloud costs one person, in the money the plans page shows them first (portal: config/plans.ts, lib/timezones.ts).
pub(crate) fn from_price(in_canada: bool) -> &'static str {
    if in_canada { "CA$19" } else { "US$15" }
}

/// Canada by the browser's clock or language, as the cloud site decides it (portal: lib/timezones.ts, currencyFor).
pub(crate) fn in_canada(zone: &str, languages: &[String]) -> bool {
    const CANADA: &str = "St_Johns Halifax Glace_Bay Moncton Goose_Bay Blanc-Sablon Montreal Toronto Nipigon Thunder_Bay Iqaluit Pangnirtung Atikokan Coral_Harbour Winnipeg Rainy_River Resolute Rankin_Inlet Regina Swift_Current Edmonton Cambridge_Bay Yellowknife Inuvik Creston Dawson_Creek Fort_Nelson Whitehorse Dawson Vancouver";
    zone.starts_with("Canada/") || zone.strip_prefix("America/").is_some_and(|city| CANADA.split(' ').any(|z| z == city)) || languages.iter().any(|l| l.to_ascii_uppercase().ends_with("-CA"))
}

/// The words for a pop-up (`what` is said in the language spoken already, because what stands in a sentence's place stays as it is): `Save`, `Replace`, or a locked feature named by `what` ("Opening a shared project").
pub(crate) fn words(kind: Kind<'_>) -> Words {
    let price = from_price(here());
    match kind {
        Kind::Save => Words {
            title: "Save your project".into(),
            lead: "It stays in this browser, and it comes along either way.",
            actions: vec![
                (Action::Cloud, "Save to SAM Cloud", format!("Open it on any computer, backed up every night, alone or with your team. From {price} a month.")),
                (Action::TakeHome, "Install for free", "Windows and Mac. Your project downloads with it.".into()),
            ],
            dismiss: "Not now",
        },
        Kind::Replace { name } => Words {
            title: format!("Open {name}?"),
            lead: "It takes the place of your project. This browser keeps one at a time.",
            actions: vec![
                (Action::Cloud, "Save to SAM Cloud", format!("Yours goes along. From {price} a month.")),
                (Action::TakeHomeAndOpen, "Install for free", "Your project downloads with it, and the other one opens.".into()),
                (Action::Open, "Open it", "Your project is removed from this browser.".into()),
            ],
            dismiss: "Keep my project open",
        },
        Kind::Full(what) if what == crate::tryout::AGENT => Words {
            title: "Connect an AI agent".into(),
            lead: "Work on your schedule with Claude, ChatGPT or Cursor.",
            actions: vec![
                (Action::Cloud, "Get SAM Cloud", format!("Sign in from your AI app, with nothing to set up. From {price} a month.")),
                (Action::Install, "Install for free", "Use an agent on your computer.".into()),
            ],
            dismiss: "Close",
        },
        Kind::Full(what) => Words {
            title: format!("{} comes with the full SAM", crate::lang::tr(what)),
            lead: "Have it in SAM Cloud, or free on your own computer.",
            actions: vec![
                (Action::Cloud, "Get SAM Cloud", format!("Your projects on any computer, backed up every night. From {price} a month.")),
                (Action::Install, "Install for free", "Windows and Mac. You make your own backups.".into()),
            ],
            dismiss: "Close",
        },
        Kind::App(what) => Words {
            title: format!("{} comes with the app", crate::lang::tr(what)),
            lead: "Install SAM to use this feature on your computer.",
            actions: vec![(Action::Install, "Install for free", "Windows and Mac, free.".into())],
            dismiss: "Close",
        },
        Kind::Cloud(what) => Words {
            title: format!("{} comes with SAM Cloud", crate::lang::tr(what)),
            lead: "One place for your schedules, your team and your settings.",
            actions: vec![(Action::Cloud, "Get SAM Cloud", format!("For one person or a whole team. From {price} a month."))],
            dismiss: "Close",
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind<'a> {
    Save,
    Replace { name: &'a str },
    /// Something only SAM Cloud has, something the cloud and the app both have, and something only the app has.
    Cloud(&'a str),
    Full(&'a str),
    App(&'a str),
}

/// Whether this person is shown Canadian dollars first.
fn here() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::in_canada_here();
    #[cfg(not(target_arch = "wasm32"))]
    true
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
    use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2, epaint::Mesh};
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

    /// The small drawn icons on the action tiles: a download into a tray (install), a sheet (a file), a cloud. Drawn with lines so
    /// they need no font.
    fn paint_icon(painter: &egui::Painter, rect: Rect, action: Action, colour: Color32) {
        let c = rect.center();
        let s = rect.width() / 2.;
        let line = Stroke::new(1.8, colour);
        match action {
            Action::Install | Action::TakeHome | Action::TakeHomeAndOpen => {
                painter.line_segment([c + Vec2::new(0., -s * 0.75), c + Vec2::new(0., s * 0.25)], line);
                painter.line_segment([c + Vec2::new(-s * 0.4, -s * 0.12), c + Vec2::new(0., s * 0.28)], line);
                painter.line_segment([c + Vec2::new(s * 0.4, -s * 0.12), c + Vec2::new(0., s * 0.28)], line);
                painter.line_segment([c + Vec2::new(-s * 0.75, s * 0.35), c + Vec2::new(-s * 0.75, s * 0.75)], line);
                painter.line_segment([c + Vec2::new(-s * 0.75, s * 0.75), c + Vec2::new(s * 0.75, s * 0.75)], line);
                painter.line_segment([c + Vec2::new(s * 0.75, s * 0.75), c + Vec2::new(s * 0.75, s * 0.35)], line);
            }
            Action::Open => {
                // A sheet with a folded corner and two lines on it.
                let (l, r, t, b, fold) = (-s * 0.55, s * 0.55, -s * 0.75, s * 0.75, s * 0.4);
                let sheet = [(l, t), (r - fold, t), (r, t + fold), (r, b), (l, b), (l, t)].map(|(x, y)| c + Vec2::new(x, y));
                painter.add(egui::Shape::line(sheet.to_vec(), line));
                painter.line_segment([c + Vec2::new(l * 0.5, s * 0.05), c + Vec2::new(r * 0.5, s * 0.05)], line);
                painter.line_segment([c + Vec2::new(l * 0.5, s * 0.4), c + Vec2::new(r * 0.5, s * 0.4)], line);
            }
            Action::Cloud => {
                // Three arcs over a flat foot.
                let mut outline: Vec<Pos2> = Vec::new();
                for (x, y, r, from, to) in [(-0.46_f32, 0.2_f32, 0.36_f32, 90_f32, 250_f32), (-0.02, -0.16, 0.5, 197., 330.), (0.5, 0.22, 0.34, 285., 450.)] {
                    for step in 0..=10 {
                        let angle = (from + (to - from) * step as f32 / 10.).to_radians();
                        outline.push(c + Vec2::new(x + angle.cos() * r, y + angle.sin() * r) * s);
                    }
                }
                painter.add(egui::Shape::closed_line(outline, line));
            }
        }
    }

    /// One action button: icon tile, a bold caption and a second line. The main one sits on the blue gradient and is as high as what
    /// it says; the cloud's says the most.
    fn action_button(ui: &mut egui::Ui, main: bool, action: Action, caption: &str, line: &str) -> egui::Response {
        let cloud = action == Action::Cloud;
        let (caption_size, line_size, side) = if cloud { (18., 13.5, 44.) } else { (16., 12.5, 38.) };
        let text = if main { Color32::WHITE } else { INK };
        // Another language may need a further line: the words stay inside the button, in its middle.
        let room = ui.available_width() - 18. - side - 14. - 14.;
        let caption = ui.painter().layout(crate::lang::tr(caption).to_owned(), crate::theme::semibold(caption_size), text, room);
        let line = ui.painter().layout(crate::lang::trs(line.to_owned()), FontId::proportional(line_size), text.gamma_multiply(0.9), room);
        let words = caption.size().y + 3. + line.size().y;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), (words + 24.).max(62.)), Sense::click());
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
        let tile = Rect::from_center_size(Pos2::new(rect.left() + 18. + side / 2., rect.center().y), Vec2::splat(side));
        painter.rect_filled(tile, CornerRadius::same(9), if main { Color32::from_rgba_unmultiplied(255, 255, 255, 40) } else { SECOND_TILE });
        paint_icon(painter, tile.shrink(9.), action, if main { Color32::WHITE } else { SECOND_ICON });
        let x = tile.right() + 14.;
        let top = rect.center().y - words / 2.;
        let below = top + caption.size().y + 3.;
        painter.galley(Pos2::new(x, top), caption, text);
        painter.galley(Pos2::new(x, below), line, text);
        response
    }

    /// A small strip button: the main one on the blue gradient with its icon, the others a light outline on the navy.
    fn mini_button(ui: &mut egui::Ui, main: Option<Action>, caption: &str) -> egui::Response {
        let font = crate::theme::semibold(13.);
        let galley = ui.painter().layout_no_wrap(crate::lang::tr(caption).to_owned(), font, Color32::WHITE);
        let icon = if main.is_some() { 20. } else { 0. };
        let size = Vec2::new(galley.size().x + 26. + icon, 28.);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        let hovered = response.hovered();
        if let Some(action) = main {
            shadow(painter, rect, 7, 2, 6, Color32::from_black_alpha(70));
            let top = if hovered { lerp(MINI_TOP, Color32::WHITE, 0.12) } else { MINI_TOP };
            gradient(painter, rect, [7.; 4], top, MINI_BOTTOM, false);
            painter.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1., MINI_BORDER), egui::StrokeKind::Inside);
            paint_icon(painter, Rect::from_center_size(Pos2::new(rect.left() + 20., rect.center().y), Vec2::splat(15.)), action, Color32::WHITE);
        } else {
            painter.rect_filled(rect, CornerRadius::same(7), Color32::from_white_alpha(if hovered { 36 } else { 20 }));
            painter.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1., Color32::from_white_alpha(115)), egui::StrokeKind::Inside);
        }
        painter.galley(Pos2::new(rect.left() + 13. + icon, rect.center().y - galley.size().y / 2.), galley, Color32::WHITE);
        response
    }

    // ------------------------------------------------------------------------------------------------ the strip and pop-ups

    /// The strip at the very top, over the menu bar, in the try-out only: the next step for whoever is here. Over a sample that is their own file; over
    /// their own project it is a place that keeps it.
    pub(crate) fn strip(ui: &mut egui::Ui, app: &mut App, ctx: &egui::Context) {
        egui::Panel::top("tryout-strip").exact_size(40.).frame(egui::Frame::NONE).show(ui, |ui| {
            let rect = ui.max_rect();
            gradient(ui.painter(), rect, [0.; 4], NAVY, NAVY_STRIP_END, true);
            let own = crate::tryout::own_project_open();
            ui.horizontal_centered(|ui| {
                ui.add_space(12.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.add_space(4.);
                    if rect.width() > 760. && mini_button(ui, None, "Install for free").clicked() {
                        act(app, ctx, Action::Install);
                    }
                    if own {
                        if mini_button(ui, Some(Action::Cloud), "Save to SAM Cloud").clicked() {
                            act(app, ctx, Action::Cloud);
                        }
                        // The practice job of "Scheduling Basics": its page takes the schedule back as an XER.
                        if crate::tryout::hands_in() && mini_button(ui, Some(Action::Open), "Hand In").clicked() {
                            let handed = project_xer(app).and_then(|(name, bytes)| crate::tryout::hand_in(&name, &bytes));
                            app.report(handed);
                        }
                    } else {
                        if mini_button(ui, None, "Get SAM Cloud").clicked() {
                            act(app, ctx, Action::Cloud);
                        }
                        if mini_button(ui, Some(Action::Open), "Open your own file").clicked() {
                            // The browser's file chooser at once: what the file is, its ending says (file_wizard.rs open_own_file).
                            #[cfg(target_arch = "wasm32")]
                            crate::file_picker::choose_upload(ctx, crate::file_wizard::OWN_FILE);
                            #[cfg(not(target_arch = "wasm32"))]
                            app.run(crate::menus::Cmd::Import, ctx);
                        }
                    }
                    let words = tr(if own { "Only this browser keeps your project." } else { "This is a sample schedule. Your own file stays on your computer." });
                    // On a phone the buttons take the width: half a sentence says nothing.
                    if ui.available_width() > 200. { ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(words).color(STRIP_TEXT).font(crate::theme::semibold(13.))).truncate());
                    }); }
                });
            });
        });
    }

    /// The pop-up the try-out asked for, if any (`tryout::popup`).
    pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
        let Some(popup) = crate::tryout::popup() else { return };
        let words = match &popup {
            crate::tryout::Popup::Save => {
                let mut said = words(Kind::Save);
                if crate::tryout::in_window() {
                    said.lead = crate::tryout::WINDOW_LINE;
                }
                said
            }
            crate::tryout::Popup::Locked(what) => words(crate::tryout::locked_kind(what)),
            crate::tryout::Popup::Replace(name) => words(Kind::Replace { name }),
        };
        let mut chosen: Option<Action> = None;
        let mut dismissed = false;
        let card = egui::Frame::NONE.fill(Color32::WHITE).corner_radius(CornerRadius::same(14)).shadow(egui::epaint::Shadow {
            offset: [0, 24],
            blur: 60,
            spread: 0,
            color: Color32::from_black_alpha(115),
        });
        // A phone is narrower than the card.
        let width = WIDTH.min(ctx.content_rect().width() - 20.);
        let modal = egui::Modal::new(egui::Id::new("sam-tryout-popup")).frame(card).show(ctx, |ui| {
            crate::kit::set_width(ui, width);
            ui.spacing_mut().item_spacing = Vec2::new(0., 0.);
            // The navy header with SAM's mark, the title and the lead line.
            let title_galley = ui.painter().layout(crate::lang::trs(words.title.clone()), crate::theme::semibold(19.), Color32::WHITE, width - 110.);
            let lead_galley = ui.painter().layout(told(words.lead).into_owned(), FontId::proportional(13.5), LEAD, width - 110.);
            let height = (title_galley.size().y + lead_galley.size().y + 44.).max(86.);
            let (header, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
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
            crate::tryout::replace(app, ctx, false);
        }
    }

    /// Whether this person is shown Canadian dollars first, by the browser's clock and languages.
    pub(super) fn in_canada_here() -> bool {
        use wasm_bindgen::{JsCast, JsValue};
        use web_sys::js_sys::{Array, Function, Object, Reflect};
        let get = |of: &JsValue, name: &str| Reflect::get(of, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED);
        let page: JsValue = web_sys::js_sys::global().into();
        let zone = get(&get(&page, "Intl"), "DateTimeFormat").dyn_into::<Function>().ok()
.and_then(|format| Reflect::construct(&format, &Array::new()).ok())
.and_then(|format| get(&format, "resolvedOptions").dyn_into::<Function>().ok().and_then(|options| options.call0(&format).ok()))
.and_then(|options: JsValue| get(&Object::from(options).into(), "timeZone").as_string())
.unwrap_or_default();
        let languages: Vec<String> = get(&get(&page, "navigator"), "languages").dyn_into::<Array>()
.map(|list| list.iter().filter_map(|l| l.as_string()).collect()).unwrap_or_default();
        in_canada(&zone, &languages)
    }

    /// What an action does: Install downloads the person's own project (once they have one) and opens the page that starts the installer;
    /// the cloud's button leaves it in this browser for the plans page and opens that page.
    fn act(app: &mut App, ctx: &egui::Context, action: Action) {
        match action {
            Action::TakeHome | Action::TakeHomeAndOpen => match download_project(app) {
                Ok(name) => {
                    ctx.open_url(egui::OpenUrl::new_tab(INSTALL_URL));
                    if action == Action::TakeHomeAndOpen {
                        crate::tryout::replace(app, ctx, true);
                    }
                    app.report(Ok(format!("{name} was downloaded. Install SAM free from the page that opened, then open the file with File > Import.")));
                }
                // What waits stays closed: the person's own project is not saved.
                Err(error) => {
                    crate::tryout::replace(app, ctx, false);
                    app.report(Err(format!("Your project could not be downloaded: {error}")));
                }
            },
            Action::Open => crate::tryout::replace(app, ctx, true),
            Action::Install => {
                if crate::tryout::own_started() {
                    match download_project(app) {
                        Ok(name) => app.report(Ok(format!("{name} was downloaded. Install SAM free from the page that opened, then open the file with File > Import."))),
                        Err(error) => app.report(Err(format!("Your project could not be downloaded: {error}"))),
                    }
                }
                ctx.open_url(egui::OpenUrl::new_tab(INSTALL_URL));
            }
            Action::Cloud => {
                // The other project stays closed: this browser keeps the person's own until the cloud has it.
                crate::tryout::replace(app, ctx, false);
                let mut address = PLANS_URL.to_owned();
                if crate::tryout::own_project_open() {
                    match project_xer(app) {
                        Ok((file, bytes)) => {
                            if let Some(session) = &app.session {
                                let project = session.document();
                                let name = if project.name.trim().is_empty() { &project.input.project.id } else { &project.name };
                                crate::tryout::leave_for_the_cloud(&file, &project.input.project.id, name, project.input.activities.len(), &bytes);
                                address.push_str(WITH_SCHEDULE);
                            }
                        }
                        Err(error) => app.report(Err(format!("Your project could not go along: {error}"))),
                    }
                }
                ctx.open_url(egui::OpenUrl::new_tab(address));
            }
        }
    }

    fn from_project(app: &App) -> bool {
        app.session.as_ref().is_some_and(sam_commands::msp_exchange::came_from_project)
    }

    fn download_project(app: &mut App) -> Result<String, String> {
        let (name, bytes) = project_file(app)?;
        crate::tryout::leaving(|| crate::files::write_new(PathBuf::from(&name), &bytes))?;
        Ok(name)
    }

    /// The open project in the format it came in: an.mpp for one from Microsoft Project, else an XER. What an.mpp cannot hold
    /// goes into an XER too, so that nobody is left without their work.
    fn project_file(app: &mut App) -> Result<(String, Vec<u8>), String> {
        if from_project(app)
            && let Some(session) = &app.session
            && let Ok((bytes, _)) = session.export_mpp_bytes()
        {
            let name = project_file_name(&session.document().input.project.id);
            return Ok((format!("{}.mpp", name.trim_end_matches(".xer")), bytes));
        }
        project_xer(app)
    }

    /// The open project as an XER file and its name: with its dates when they are calculated, else its inputs alone.
    fn project_xer(app: &mut App) -> Result<(String, Vec<u8>), String> {
        let session = app.session.as_ref().ok_or("No project is open.")?;
        let name = project_file_name(&session.document().input.project.id);
        let path = PathBuf::from(&name);
        let version = session.default_xer_version();
        use sam_commands::xer_export::Mode;
        // A project made with File > New has no source file: its export needs a date and a currency, as the Export
        // window fills them (today's date and the base currency). An imported project takes both from its file.
        let (date, currency) = if session.document().source_xer.is_none() {
            (crate::date_picker::local_today().format("%Y-%m-%d").to_string(), crate::rate_display::base_currency())
        } else {
            (String::new(), String::new())
        };
        let (mode, preview) = match session.preview_xer_export_version(&path, &date, &currency, None, Mode::Calculated, version) {
            Ok(preview) => (Mode::Calculated, preview),
            Err(_) => (Mode::Inputs, session.preview_xer_export_version(&path, &date, &currency, None, Mode::Inputs, version)?),
        };
        let (_, bytes) = session.commit_xer_export_version_bytes(&path, &date, &currency, None, mode, version, &preview.approval_sha256)?;
        Ok((name, bytes))
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pop_ups_offer_the_action_that_opens_each_feature() {
        let save = words(Kind::Save);
        assert_eq!((save.title.as_str(), save.dismiss), ("Save your project", "Not now"));
        assert_eq!(save.actions.iter().map(|(a, ..)| *a).collect::<Vec<_>>(), [Action::Cloud, Action::TakeHome]);
        // Another project never takes the place of the person's own without a word, and the two ways that keep it come first.
        let other = words(Kind::Replace { name: "Tower" });
        assert_eq!((other.title.as_str(), other.dismiss), ("Open Tower?", "Keep my project open"));
        assert_eq!(other.actions.iter().map(|(a, ..)| *a).collect::<Vec<_>>(), [Action::Cloud, Action::TakeHomeAndOpen, Action::Open]);
        assert_eq!(words(Kind::Cloud("Opening a shared project")).title, "Opening a shared project comes with SAM Cloud");
        assert_eq!(words(crate::tryout::locked_kind(crate::tryout::AGENT)).title, "Connect an AI agent");
        // Whatever offers the cloud offers it first and says what it costs.
        for kind in [Kind::Save, Kind::Replace { name: "Tower" }, Kind::Cloud("X"), Kind::Full("X"), Kind::Full(crate::tryout::AGENT)] {
            let first = &words(kind).actions[0];
            assert!(first.0 == Action::Cloud && first.2.ends_with(&format!("From {} a month.", from_price(here()))), "{kind:?}");
        }
    }

    #[test]
    fn the_price_is_in_the_money_of_the_place() {
        let said = |l: &[&str]| l.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
        assert!(in_canada("America/Vancouver", &[]) && in_canada("Canada/Atlantic", &[]) && in_canada("Europe/Paris", &said(&["fr-CA", "en"])));
        assert!(!in_canada("America/Chicago", &said(&["en-US"])) && !in_canada("", &[]) && !in_canada("Vancouver", &[]));
        assert_eq!((from_price(true), from_price(false)), ("CA$19", "US$15"));
    }

    #[test]
    fn the_downloaded_file_is_named_after_the_project() {
        assert_eq!(project_file_name("MGCC"), "MGCC.xer");
        assert_eq!(project_file_name("BEW/1000"), "BEW-1000.xer");
        assert_eq!(project_file_name("  "), "My project.xer");
        assert_eq!(project_file_name("a:b?"), "a-b-.xer");
    }
}
