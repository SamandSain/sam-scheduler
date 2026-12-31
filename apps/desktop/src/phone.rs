//! SAM in the browser of a phone. The toolbars, the two side bars, the details and the
//! status chips of a desk screen left an eighth of a phone for the schedule. There the schedule has the screen: over it stand the menu bar and
//! one row for a finger, the open window's name (a press lists the others), the chart, the network, larger, smaller, Schedule and Details.
//! Everything else is in the menus as before. A phone held sideways and a very small window get the same.
use crate::app::{App, ToolPlace, View};
use crate::lang::{told, tr};
use crate::menus::{BARS, Cmd, Dock, Tool};
use eframe::egui;

/// The row's height: a finger needs about 44 points.
pub(crate) const ROW: f32 = 46.;

/// Whether a window of this size is a phone's: narrower than any tablet, or as low as a phone held sideways.
pub(crate) fn small(size: egui::Vec2) -> bool { size.x < 700. || size.y < 440. }

/// The commands of the row, in order; what the open window does not have is greyed as in the toolbars.
const COMMANDS: [Cmd; 6] = [Cmd::ShowGantt, Cmd::NetworkView, Cmd::ZoomIn, Cmd::ZoomOut, Cmd::Schedule, Cmd::ToggleDetails];

fn tools() -> impl Iterator<Item = &'static Tool> { BARS.iter().flat_map(|bar| bar.tools) }

impl App {
    pub(crate) fn phone_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::horizontal().id_salt("phone-row").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.spacing_mut().button_padding = egui::vec2(8., 8.);
            let name = egui::RichText::new(told(self.view.caption())).font(crate::theme::semibold(crate::theme::BODY));
            ui.menu_button((egui::Atom::from(name), crate::theme::caret_atom(true)), |ui| {
                crate::kit::set_min_width(ui, 240.);
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 150.).max(180.)).show(ui, |ui| {
                    for tool in BARS.iter().filter(|bar| bar.dock == Dock::Left).flat_map(|bar| bar.tools).filter(|t| crate::menus::shown(t.cmd)) {
                        let enabled = self.command_available(tool.cmd) && self.enabled(tool.when);
                        let words = egui::Atom::from(tr(tool.caption()));
                        let row = match crate::icons::for_tool(tool) { Some(icon) => egui::Button::new((crate::icons::atom(icon, 22.), words)), None => egui::Button::new(words) };
                        if ui.add_enabled(enabled, row.min_size(egui::vec2(ui.available_width(), 42.)).frame_when_inactive(false)).clicked() {
                            ui.close();
                            self.run(tool.cmd, ctx);
                        }
                    }
                });
            });
            crate::kit::rule(ui);
            for cmd in COMMANDS {
                if cmd != Cmd::ToggleDetails && self.view != View::Activities { continue; }
                if let Some(tool) = tools().find(|t| t.cmd == cmd) { self.tool(ui, ctx, tool, ToolPlace::Phone); }
            }
        }));
    }
}

/// egui lets a finger scroll only after it has felt one, so the first swipe on a page did nothing. Where the finger is the pointer (a
/// phone, a tablet), it's told at the start: a touch that ends and never began.
#[cfg(target_arch = "wasm32")]
pub(crate) fn expect_finger(raw: &mut egui::RawInput) {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if web_sys::window().and_then(|w| w.match_media("(pointer: coarse)").ok().flatten()).is_some_and(|m| m.matches()) {
        // eframe's own number for the screen of a web page is 0.
        raw.events.push(egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(u64::MAX), phase: egui::TouchPhase::End, pos: egui::Pos2::ZERO, force: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_small_both_ways_round_and_a_tablet_is_not() {
        for (w, h) in [(390., 844.), (844., 390.), (360., 740.), (430., 932.), (932., 430.)] { assert!(small(egui::vec2(w, h)), "{w} by {h}"); }
        for (w, h) in [(768., 1024.), (1024., 768.), (820., 1180.), (960., 640.), (1280., 600.)] { assert!(!small(egui::vec2(w, h)), "{w} by {h}"); }
    }

    #[test]
    fn every_command_of_the_row_has_its_button() {
        for cmd in COMMANDS { assert!(tools().any(|t| t.cmd == cmd), "{cmd:?} is in no toolbar"); }
    }

    /// A table as SAM's tables are: rows that scroll up and down, inside an area that scrolls sideways. A finger goes from `from` to `to`.
    /// Gives how far the rows and the columns have moved while it is still down.
    fn swiped(from: egui::Pos2, to: egui::Pos2) -> (f32, f32) {
        let ctx = egui::Context::default();
        let touch = |phase, pos| egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(1), phase, pos, force: None };
        let (mut rows, mut columns, mut time) = (0., 0., 0.);
        let mut pass = |events: Vec<egui::Event>| {
            time += 1. / 60.;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390., 600.))), time: Some(time), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let across = egui::ScrollArea::horizontal().id_salt("x").auto_shrink(false).show(ui, |ui| {
                    ui.set_min_width(1200.);
                    let down = egui::ScrollArea::vertical().id_salt("y").auto_shrink(false).show(ui, |ui| {
                        for _ in 0..100 { ui.allocate_exact_size(egui::vec2(1200., 28.), egui::Sense::click()); }
                    });
                    rows = down.state.clamped_offset().y;
                });
                columns = across.state.clamped_offset().x;
                // An area beside the table, which must not take the table's swipe.
                let beside = egui::ScrollArea::horizontal().id_salt("beside").show(ui, |ui| ui.set_min_width(1200.));
                assert_eq!(beside.state.clamped_offset().x, 0.);
            }).textures_delta.clear();
        };
        // The page tells of the finger before the first swipe (expect_finger).
        pass(vec![touch(egui::TouchPhase::End, egui::Pos2::ZERO)]);
        pass(vec![]);
        pass(vec![touch(egui::TouchPhase::Start, from), egui::Event::PointerMoved(from), egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        for step in 1..=20 {
            let at = from + (to - from) * step as f32 / 20.;
            pass(vec![touch(egui::TouchPhase::Move, at), egui::Event::PointerMoved(at)]);
        }
        pass(vec![]);
        (rows, columns)
    }

    #[test]
    fn a_swipe_moves_a_table_both_ways() {
        let (rows, columns) = swiped(egui::pos2(300., 400.), egui::pos2(300., 200.));
        assert!((150. ..=200.).contains(&rows) && columns == 0., "up: rows {rows}, columns {columns}");
        let (rows, columns) = swiped(egui::pos2(300., 300.), egui::pos2(100., 300.));
        assert!((150. ..=200.).contains(&columns) && rows == 0., "to the left: rows {rows}, columns {columns}");
        // A thumb never goes quite straight: the columns stay where they are.
        let (rows, columns) = swiped(egui::pos2(300., 400.), egui::pos2(280., 200.));
        assert!(rows > 150. && columns == 0., "a little aslant: rows {rows}, columns {columns}");
    }
}
