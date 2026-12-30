//! The whole program from right to left, for SAM in Persian: menus, tables, windows and the Gantt chart begin at the right edge.
//!
//! No window knows about it. Every window is laid out from left to right as always; then the finished picture is turned about its middle,
//! and the mouse on the way in is turned the same way. What must not be read in a mirror stays upright and only changes its place: texts,
//! pictures, check marks and the icons (`icons::paint`, except those that point somewhere). Inside a text the mouse and the typing cursor
//! are turned about the text's own middle (vendor/egui text_selection `turned`, marked "SAM:").
use eframe::egui::{self, Context, CornerRadius, CursorIcon, Event, FullOutput, Key, Pos2, RawInput, Rect, Shape, emath::TSTransform, epaint::ClippedShape};
use std::sync::Arc;

fn wanted_id() -> egui::Id { egui::Id::unique("sam-from-the-right") }

/// From the next pass on, `ctx` draws from the right edge (`on`) or from the left.
pub fn set(ctx: &Context, on: bool) {
    if ctx.data(|d| d.get_temp::<bool>(wanted_id())).unwrap_or(false) == on { return; }
    ctx.data_mut(|d| d.insert_temp(wanted_id(), on));
    ctx.add_plugin(Mirror::default());
    ctx.request_repaint();
}

/// The pass being drawn on this thread will be turned.
pub fn is_on() -> bool { egui::text_selection::mirrored() }

/// The arrows on buttons that lead back and on, for the side they lead to.
pub fn pointing(arrow: &'static str) -> &'static str {
    match arrow { "|\u{25C0}" if is_on() => "\u{25B6}|", "\u{25C0}" if is_on() => "\u{25B6}", "\u{25B6}" if is_on() => "\u{25C0}", "\u{25B6}|" if is_on() => "|\u{25C0}", _ => arrow }
}

/// "Left" and "Right" as they name how a text or a box is aligned. In a turned picture the left of the layout is seen at the right, and on
/// paper it is still the left: the words for both are its beginning and its end.
pub fn side(word: &'static str) -> &'static str {
    match word { "Left" if is_on() => "At the Beginning", "Right" if is_on() => "At the End", _ => word }
}

/// "Left" and "Right" as they say where a label stands beside its bar.
pub fn beside(word: &'static str) -> &'static str {
    match word { "Left" if is_on() => "Before the Bar", "Right" if is_on() => "After the Bar", _ => word }
}

fn upright_id() -> egui::Id { egui::Id::unique("sam-upright-areas") }

/// What is drawn into `area` in this pass (with a clip inside it) is a picture of something printed: it moves as a whole and is not turned.
pub fn keep_upright(ctx: &Context, area: Rect) {
    if is_on() { ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Rect>>(upright_id()).push(area)); }
}

/// Left and right edge added up: x becomes `sum - x`.
#[derive(Default)]
struct Mirror { on: bool, sum: f32 }

impl egui::Plugin for Mirror {
    fn debug_name(&self) -> &'static str { "sam-mirror" }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        self.on = ctx.data(|d| d.get_temp::<bool>(wanted_id())).unwrap_or(false);
        egui::text_selection::set_mirrored(self.on);
        if !self.on { return; }
        let screen = input.screen_rect.unwrap_or_else(|| ctx.viewport_rect());
        self.sum = screen.min.x + screen.max.x;
        // In a text the arrows go where they point; everywhere else to the neighbour that is seen there.
        let typing = ctx.text_edit_focused();
        for event in &mut input.events {
            match event {
                Event::PointerMoved(pos) | Event::PointerButton { pos, .. } | Event::Touch { pos, .. } | Event::MiddleClickPaste { pos, .. } => pos.x = self.sum - pos.x,
                Event::MouseMoved(delta) | Event::MouseWheel { delta, .. } => delta.x = -delta.x,
                // A Persian keyboard writes ۵ and ٫: SAM counts and shows 5 and "." in every field. In a pasted sentence they stay.
                Event::Text(text) if text.chars().count() == 1 => *text = plain_digits(text),
                Event::Paste(text) if !text.chars().any(char::is_alphabetic) => *text = plain_digits(text),
                Event::Key { key, modifiers, .. } if !typing && !modifiers.alt => *key = match *key {
                    Key::ArrowLeft => Key::ArrowRight,
                    Key::ArrowRight => Key::ArrowLeft,
                    other => other,
                },
                _ => {}
            }
        }
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if !self.on { return; }
        let upright: Vec<Rect> = ctx.data_mut(|d| d.remove_temp(upright_id())).unwrap_or_default();
        for ClippedShape { clip_rect, shape, transform_after_tessellation: after } in &mut output.shapes {
            if let Some(area) = upright.iter().find(|a| a.expand(0.5).contains_rect(*clip_rect)) && *after == TSTransform::IDENTITY {
                let by = egui::vec2(self.sum - area.min.x - area.max.x, 0.);
                shape.translate(by);
                *clip_rect = clip_rect.translate(by);
                continue;
            }
            if *after == TSTransform::IDENTITY {
                // A Latin text cut off at the end of its cell shows its beginning, as it does from left to right, and is cut where it began.
                if let Shape::Text(text) = shape && text.angle == 0. && !from_right_to_left(text.galley.text()) {
                    let seen = text.galley.rect.translate(text.pos.to_vec2());
                    if seen.max.x > clip_rect.max.x + 0.5 && seen.min.x >= clip_rect.min.x - 0.5 {
                        text.pos.x += self.sum - clip_rect.max.x - seen.min.x;
                        *clip_rect = turned(clip_rect.with_min_x(seen.min.x), self.sum);
                        continue;
                    }
                }
                turn(shape, self.sum);
            } else {
                // A window growing into its place: its shapes turn about nought in their own space, and its place about the middle.
                turn(shape, 0.);
                after.translation.x = self.sum - after.translation.x;
            }
            *clip_rect = turned(*clip_rect, self.sum);
        }
        let platform = &mut output.platform_output;
        platform.cursor_icon = match platform.cursor_icon {
            CursorIcon::ResizeEast => CursorIcon::ResizeWest,
            CursorIcon::ResizeWest => CursorIcon::ResizeEast,
            CursorIcon::ResizeNeSw => CursorIcon::ResizeNwSe,
            CursorIcon::ResizeNwSe => CursorIcon::ResizeNeSw,
            CursorIcon::ResizeNorthEast => CursorIcon::ResizeNorthWest,
            CursorIcon::ResizeNorthWest => CursorIcon::ResizeNorthEast,
            CursorIcon::ResizeSouthEast => CursorIcon::ResizeSouthWest,
            CursorIcon::ResizeSouthWest => CursorIcon::ResizeSouthEast,
            other => other,
        };
        if let Some(ime) = &mut platform.ime {
            ime.rect = turned(ime.rect, self.sum);
            ime.cursor_rect = turned(ime.cursor_rect, self.sum);
        }
        // A screen reader points at what is seen.
        if let Some(update) = &mut platform.accesskit_update {
            let sum = f64::from(self.sum);
            for (_, node) in &mut update.nodes {
                if let Some(b) = node.bounds() { node.set_bounds(egui::accesskit::Rect { x0: sum - b.x1, x1: sum - b.x0, ..b }); }
            }
        }
    }
}

fn turned(r: Rect, sum: f32) -> Rect { Rect::from_min_max(Pos2::new(sum - r.max.x, r.min.y), Pos2::new(sum - r.min.x, r.max.y)) }

fn turn(shape: &mut Shape, sum: f32) {
    let about = |p: &mut Pos2| p.x = sum - p.x;
    match shape {
        Shape::Noop => {}
        Shape::Vec(shapes) => for s in shapes { turn(s, sum); },
        Shape::Circle(c) => about(&mut c.center),
        Shape::Ellipse(e) => { about(&mut e.center); e.angle = -e.angle; }
        Shape::LineSegment { points, .. } => points.iter_mut().for_each(about),
        Shape::Path(path) => {
            let own = if is_check_mark(&path.points) && !path.closed { path.points[0].x + path.points[2].x } else { sum };
            let place = sum - own;
            for p in &mut path.points { p.x = if own == sum { sum - p.x } else { p.x + place }; }
            // Filled outlines are drawn clockwise.
            if path.closed { path.points.reverse(); }
        }
        Shape::Band(band) => {
            for p in &mut band.points { p.x = sum - p.x; }
            band.points.reverse();
            band.angle = -band.angle;
        }
        Shape::Rect(r) => {
            r.rect = turned(r.rect, sum);
            r.corner_radius = CornerRadius { nw: r.corner_radius.ne, ne: r.corner_radius.nw, sw: r.corner_radius.se, se: r.corner_radius.sw };
            r.angle = -r.angle;
        }
        Shape::Text(text) => {
            let seen = if text.angle == 0. { text.galley.rect.translate(text.pos.to_vec2()) } else { text.visual_bounding_rect() };
            text.pos.x += sum - seen.max.x - seen.min.x;
        }
        Shape::Mesh(mesh) => {
            let mesh = Arc::make_mut(mesh);
            if mesh.texture_id == egui::TextureId::default() {
                for v in &mut mesh.vertices { about(&mut v.pos); }
            } else {
                // A picture.
                let bounds = mesh.calc_bounds();
                let by = sum - bounds.max.x - bounds.min.x;
                for v in &mut mesh.vertices { v.pos.x += by; }
            }
        }
        Shape::QuadraticBezier(curve) => curve.points.iter_mut().for_each(about),
        Shape::CubicBezier(curve) => curve.points.iter_mut().for_each(about),
        Shape::Callback(callback) => callback.rect = turned(callback.rect, sum),
    }
}

/// Persian and Arabic digits, the decimal mark and the mark between thousands as SAM reads them.
fn plain_digits(text: &str) -> String {
    let digit = |c: char, nought: char| char::from_digit(c as u32 - nought as u32, 10).unwrap_or(c);
    text.chars().map(|c| match c { '۰'..='۹' => digit(c, '۰'), '٠'..='٩' => digit(c, '٠'), '٫' => '.', '٬' => ',', other => other }).collect()
}

/// egui's check mark: down to the lowest point and up again, always going right, and its arms are not equally high; an arrow head is the same from both sides or turns back.
fn is_check_mark(points: &[Pos2]) -> bool {
    matches!(points, [a, b, c] if a.x < b.x && b.x < c.x && b.y > a.y && b.y > c.y && (c.x - a.x) < 24. && (a.y - c.y).abs() > 0.5)
}

/// A text with any letter of a language read from the right is one of its sentences (epaint `leans_right`), whatever word it begins with.
fn from_right_to_left(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Sense, vec2};

    fn screen() -> Rect { Rect::from_min_size(Pos2::ZERO, vec2(400., 200.)) }
    fn pass(ctx: &Context, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) -> FullOutput {
        let mut output = ctx.run_ui(RawInput { screen_rect: Some(screen()), events, ..Default::default() }, ui);
        output.textures_delta.clear();
        output
    }

    #[test]
    fn the_picture_turns_the_text_stays_upright_and_a_click_lands_where_it_is_seen() {
        let ctx = Context::default();
        set(&ctx, true);
        let mut clicked = 0;
        let button = Rect::from_min_size(Pos2::new(10., 10.), vec2(60., 20.));
        let mut draw = |ui: &mut egui::Ui| {
            ui.painter().rect_filled(button, CornerRadius { nw: 3, ..CornerRadius::ZERO }, egui::Color32::RED);
            ui.painter().text(button.min, egui::Align2::LEFT_TOP, "Pour", egui::FontId::proportional(12.), egui::Color32::BLACK);
            if ui.interact(button, egui::Id::new("b"), Sense::click()).clicked() { clicked += 1; }
        };
        let output = pass(&ctx, vec![], &mut draw);
        let rect = output.shapes.iter().find_map(|s| match &s.shape { Shape::Rect(r) if r.fill == egui::Color32::RED => Some(r.clone()), _ => None }).unwrap();
        assert_eq!((rect.rect, rect.corner_radius), (Rect::from_min_size(Pos2::new(330., 10.), vec2(60., 20.)), CornerRadius { ne: 3, ..CornerRadius::ZERO }));
        let text = output.shapes.iter().find_map(|s| match &s.shape { Shape::Text(t) if t.galley.text() == "Pour" => Some(t.clone()), _ => None }).unwrap();
        assert!((text.pos.x + text.galley.rect.max.x - 390.).abs() < 0.01, "it ends where the button ends: {}", text.pos.x);
        let at = Pos2::new(360., 20.);
        let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        pass(&ctx, vec![Event::PointerMoved(at), press(true)], &mut draw);
        pass(&ctx, vec![press(false)], &mut draw);
        assert_eq!(clicked, 1);
        set(&ctx, false);
        assert!(!is_on() || { pass(&ctx, vec![], |_| {}); !is_on() });
    }

    #[test]
    fn a_click_into_a_field_puts_the_cursor_under_the_mouse() {
        let ctx = Context::default();
        set(&ctx, true);
        let mut words = "Pour slab".to_owned();
        let place = Rect::from_min_size(Pos2::new(20., 20.), vec2(150., 22.));
        let id = egui::Id::new("field");
        let mut draw = |ui: &mut egui::Ui| { ui.put(place, egui::TextEdit::singleline(&mut words).id(id)); };
        pass(&ctx, vec![], &mut draw);
        let output = pass(&ctx, vec![], &mut draw);
        let text = output.shapes.iter().find_map(|s| match &s.shape { Shape::Text(t) if t.galley.text() == "Pour slab" => Some(t.clone()), _ => None }).unwrap();
        // Between "Pour" and " slab", as it is seen.
        let x = text.pos.x + text.galley.pos_from_cursor(egui::text::CCursor::new(4)).min.x;
        let at = Pos2::new(x, 31.);
        let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        pass(&ctx, vec![Event::PointerMoved(at), press(true)], &mut draw);
        pass(&ctx, vec![press(false)], &mut draw);
        let output = pass(&ctx, vec![Event::Text("X".into())], &mut draw);
        assert_eq!(words, "PourX slab");
        let caret = output.platform_output.ime.unwrap().cursor_rect.center().x;
        let text = output.shapes.iter().find_map(|s| match &s.shape { Shape::Text(t) if t.galley.text() == "PourX slab" => Some(t.clone()), _ => None });
        if let Some(text) = text {
            let seen = text.pos.x + text.galley.pos_from_cursor(egui::text::CCursor::new(5)).min.x;
            assert!((caret - seen).abs() < 2., "the cursor stands behind the letter just typed: {caret} and {seen}");
        }
    }

    #[test]
    fn numbers_typed_on_a_persian_keyboard_are_read() {
        assert_eq!((plain_digits("۱۲٫۵"), plain_digits("٣٬٠٠٠"), plain_digits("د")), ("12.5".into(), "3,000".into(), "د".into()));
        let ctx = Context::default();
        set(&ctx, true);
        let mut words = String::new();
        let id = egui::Id::new("days");
        let mut draw = |ui: &mut egui::Ui| { ui.add(egui::TextEdit::singleline(&mut words).id(id)); ui.memory_mut(|m| m.request_focus(id)); };
        pass(&ctx, vec![], &mut draw);
        pass(&ctx, vec![], &mut draw);
        pass(&ctx, vec![Event::Text("۲".into()), Event::Text("۰".into())], &mut draw);
        pass(&ctx, vec![Event::Paste("۵ طبقه".into())], &mut draw);
        assert_eq!(words, "20۵ طبقه");
    }

    #[test]
    fn a_check_mark_keeps_its_look_and_an_arrow_turns() {
        assert!(is_check_mark(&[Pos2::new(2., 6.), Pos2::new(5., 9.), Pos2::new(11., 2.)]));
        assert!(!is_check_mark(&[Pos2::new(2., 2.), Pos2::new(8., 6.), Pos2::new(2., 10.)]), "an arrow head to the right");
        let mut arrow = Shape::line(vec![Pos2::new(2., 2.), Pos2::new(8., 6.), Pos2::new(2., 10.)], egui::Stroke::new(1., egui::Color32::BLACK));
        turn(&mut arrow, 100.);
        assert!(matches!(&arrow, Shape::Path(p) if p.points[1] == Pos2::new(92., 6.)));
        let mut check = Shape::line(vec![Pos2::new(2., 6.), Pos2::new(5., 9.), Pos2::new(11., 2.)], egui::Stroke::new(1., egui::Color32::BLACK));
        turn(&mut check, 100.);
        assert!(matches!(&check, Shape::Path(p) if p.points == [Pos2::new(89., 6.), Pos2::new(92., 9.), Pos2::new(98., 2.)]));
    }
}
