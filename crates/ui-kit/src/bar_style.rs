//! The standard Bar Style pictures: the endpoint shapes, bar shapes and fill patterns of the standard Bars dialog, drawn
//! The standard order (sam_domain::layouts::COMPAT_END_SHAPES, COMPAT_BAR_SHAPES, COMPAT_PATTERNS), but not their pictures. Codes whose use
//! The standard built-in layouts show are drawn as the standard behaviour uses them (bar shapes 0 to 6; endpoint 2, the summary bar's downward ends;
//! 4, the milestone diamond; patterns 0 solid, 4 and 5 the baselines' hatches); the other pictures are SAM's reading of
//! The standard list order. Each list item is named by its code, as the standard are.
use crate::lang::told;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// middle, 6 its bottom half; 0 draws no bar.
pub fn middle_extent(code: u8, y0: f32, y1: f32) -> Option<(f32, f32)> {
    let h = y1 - y0;
    let thin = (h * 0.35).max(2.);
    let mid = (y0 + y1) / 2.;
    Some(match code {
        1 => (y0, y1),
        2 => (y0, y0 + thin),
        3 => (y0, mid),
        4 => (y1 - thin, y1),
        5 => (mid - thin / 2., mid + thin / 2.),
        6 => (mid, y1),
        _ => return None,
    })
}

/// Words for each code (the lists name their items by code, as the standard do; these are the hints).
pub fn end_shape_words(code: u8) -> &'static str {
    match code {
        0 => "None",
        1 => "Triangle up",
        2 => "Triangle down",
        3 => "Bar",
        4 => "Diamond",
        10 => "Circle",
        11 => "Square",
        5 => "Arrow down",
        6 => "Arrow up",
        7 => "Star",
        15 => "Triangle left with bar",
        14 => "Triangle right with bar",
        13 => "Triangle left",
        12 => "Triangle right",
        16 => "Open triangle up",
        17 => "Open triangle down",
        18 => "Open diamond",
        19 => "Open circle",
        20 => "Open square",
        21 => "Cross",
        22 => "Plus",
        23 => "Bracket left",
        24 => "Bracket right",
        25 => "Flag",
        26 => "Hexagon",
        27 => "Bow tie",
        _ => "Shape",
    }
}
pub fn bar_shape_words(code: u8) -> &'static str {
    match code {
        0 => "None",
        1 => "Full",
        2 => "Thin top",
        3 => "Top half",
        4 => "Thin bottom",
        5 => "Thin middle",
        6 => "Bottom half",
        _ => "Bar",
    }
}
pub fn pattern_words(code: u8) -> &'static str {
    match code {
        0 => "Solid",
        1 => "Clear",
        9 => "Light shade",
        8 => "Medium shade",
        10 => "Dark shade",
        2 => "Horizontal lines",
        3 => "Vertical lines",
        4 => "Forward diagonal",
        5 => "Backward diagonal",
        6 => "Cross",
        7 => "Diagonal cross",
        _ => "Pattern",
    }
}

/// A rectangle filled in pattern `pattern` of `color`. Solid is the plain fill the chart has always drawn.
pub fn fill(painter: &Painter, rect: Rect, rounding: f32, pattern: u8, color: Color32) {
    let outline = Stroke::new(1., color);
    match pattern {
        0 => {
            painter.rect_filled(rect, rounding, color);
        }
        1 => {
            painter.rect_stroke(rect, rounding, outline, egui::StrokeKind::Inside);
        }
        8 | 9 | 10 => {
            let alpha = match pattern {
                9 => 70,
                8 => 130,
                _ => 195,
            };
            painter.rect_filled(rect, rounding, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha));
            painter.rect_stroke(rect, rounding, outline, egui::StrokeKind::Inside);
        }
        _ => {
            let clip = painter.with_clip_rect(painter.clip_rect().intersect(rect));
            let line = Stroke::new(1., color);
            let step = 4.;
            let (w, h) = (rect.width(), rect.height());
            let horizontal = matches!(pattern, 2 | 6);
            let vertical = matches!(pattern, 3 | 6);
            let forward = matches!(pattern, 4 | 7);
            let backward = matches!(pattern, 5 | 7);
            if horizontal {
                let mut y = rect.top() + step / 2.;
                while y < rect.bottom() {
                    clip.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], line);
                    y += step;
                }
            }
            if vertical {
                let mut x = rect.left() + step / 2.;
                while x < rect.right() {
                    clip.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], line);
                    x += step;
                }
            }
            if forward || backward {
                let mut d = -h;
                while d < w {
                    if forward {
                        clip.line_segment([Pos2::new(rect.left() + d, rect.bottom()), Pos2::new(rect.left() + d + h, rect.top())], line);
                    }
                    if backward {
                        clip.line_segment([Pos2::new(rect.left() + d, rect.top()), Pos2::new(rect.left() + d + h, rect.bottom())], line);
                    }
                    d += step;
                }
            }
            painter.rect_stroke(rect, rounding, outline, egui::StrokeKind::Inside);
        }
    }
}

fn polygon(painter: &Painter, points: Vec<Pos2>, color: Color32, pattern: u8) {
    if pattern == 1 {
        painter.add(Shape::closed_line(points, Stroke::new(1.2, color)));
    } else {
        let fill = match pattern {
            9 => Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70),
            8 => Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 130),
            10 => Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 195),
            _ => color,
        };
        painter.add(Shape::convex_polygon(points, fill, Stroke::new(if fill == color { 0. } else { 1. }, color)));
    }
}
fn open(painter: &Painter, points: Vec<Pos2>, color: Color32) {
    painter.add(Shape::closed_line(points, Stroke::new(1.4, color)));
}

/// endpoint shape `code` centred on `c`, `w` half wide and `h` half high (the milestone diamond is 5 by 6 points).
pub fn end_shape(painter: &Painter, c: Pos2, w: f32, h: f32, code: u8, color: Color32, pattern: u8) {
    let p = |x: f32, y: f32| c + Vec2::new(x * w, y * h);
    match code {
        1 => polygon(painter, vec![p(-1., 5. / 6.), p(0., -1.), p(1., 5. / 6.)], color, pattern),
        2 => polygon(painter, vec![p(-1., -5. / 6.), p(1., -5. / 6.), p(0., 1.)], color, pattern),
        3 => fill(painter, Rect::from_min_max(p(-0.3, -1.), p(0.3, 1.)), 0., pattern, color),
        4 => polygon(painter, vec![p(-1., 0.), p(0., -1.), p(1., 0.), p(0., 1.)], color, pattern),
        10 => {
            if pattern == 1 {
                painter.circle_stroke(c, w, Stroke::new(1.2, color));
            } else {
                painter.circle_filled(c, w, color);
            }
        }
        11 => fill(painter, Rect::from_center_size(c, Vec2::new(1.6 * w, 1.6 * w)), 0., pattern, color),
        5 => {
            fill(painter, Rect::from_min_max(p(-0.25, -1.), p(0.25, 0.1)), 0., pattern, color);
            polygon(painter, vec![p(-0.9, 0.1), p(0.9, 0.1), p(0., 1.)], color, pattern);
        }
        6 => {
            fill(painter, Rect::from_min_max(p(-0.25, -0.1), p(0.25, 1.)), 0., pattern, color);
            polygon(painter, vec![p(-0.9, -0.1), p(0., -1.), p(0.9, -0.1)], color, pattern);
        }
        7 => {
            // A four-pointed star.
            let pts: Vec<Pos2> = (0..8)
.map(|i| {
                    let a = std::f32::consts::FRAC_PI_4 * i as f32 - std::f32::consts::FRAC_PI_2;
                    let r = if i % 2 == 0 { 1. } else { 0.4 };
                    p(r * a.cos(), r * a.sin())
                })
.collect();
            for i in 0..4 {
                polygon(painter, vec![c, pts[(2 * i + 7) % 8], pts[2 * i], pts[2 * i + 1]], color, pattern);
            }
        }
        12 => polygon(painter, vec![p(-0.8, -1.), p(1., 0.), p(-0.8, 1.)], color, pattern),
        13 => polygon(painter, vec![p(0.8, -1.), p(-1., 0.), p(0.8, 1.)], color, pattern),
        14 => {
            polygon(painter, vec![p(-0.8, -1.), p(0.6, 0.), p(-0.8, 1.)], color, pattern);
            fill(painter, Rect::from_min_max(p(0.7, -1.), p(1., 1.)), 0., 0, color);
        }
        15 => {
            polygon(painter, vec![p(0.8, -1.), p(-0.6, 0.), p(0.8, 1.)], color, pattern);
            fill(painter, Rect::from_min_max(p(-1., -1.), p(-0.7, 1.)), 0., 0, color);
        }
        16 => open(painter, vec![p(-1., 5. / 6.), p(0., -1.), p(1., 5. / 6.)], color),
        17 => open(painter, vec![p(-1., -5. / 6.), p(1., -5. / 6.), p(0., 1.)], color),
        18 => open(painter, vec![p(-1., 0.), p(0., -1.), p(1., 0.), p(0., 1.)], color),
        19 => {
            painter.circle_stroke(c, w, Stroke::new(1.4, color));
        }
        20 => {
            painter.rect_stroke(Rect::from_center_size(c, Vec2::new(1.6 * w, 1.6 * w)), 0., Stroke::new(1.4, color), egui::StrokeKind::Inside);
        }
        21 => {
            let s = Stroke::new(2., color);
            painter.line_segment([p(-0.8, -0.8), p(0.8, 0.8)], s);
            painter.line_segment([p(-0.8, 0.8), p(0.8, -0.8)], s);
        }
        22 => {
            let s = Stroke::new(2., color);
            painter.line_segment([p(-1., 0.), p(1., 0.)], s);
            painter.line_segment([p(0., -1.), p(0., 1.)], s);
        }
        23 => {
            painter.add(Shape::line(vec![p(0.6, -1.), p(-0.4, -1.), p(-0.4, 1.), p(0.6, 1.)], Stroke::new(1.6, color)));
        }
        24 => {
            painter.add(Shape::line(vec![p(-0.6, -1.), p(0.4, -1.), p(0.4, 1.), p(-0.6, 1.)], Stroke::new(1.6, color)));
        }
        25 => {
            painter.line_segment([p(-0.6, -1.), p(-0.6, 1.)], Stroke::new(1.4, color));
            polygon(painter, vec![p(-0.6, -1.), p(1., -0.55), p(-0.6, -0.1)], color, pattern);
        }
        26 => polygon(painter, vec![p(-1., 0.), p(-0.5, -1.), p(0.5, -1.), p(1., 0.), p(0.5, 1.), p(-0.5, 1.)], color, pattern),
        27 => {
            polygon(painter, vec![p(-1., -1.), p(0., 0.), p(-1., 1.)], color, pattern);
            polygon(painter, vec![p(1., -1.), p(1., 1.), p(0., 0.)], color, pattern);
        }
        _ => {}
    }
}

/// A small picture of one list item, for the Bar Style lists and the legend: an endpoint, a bar shape or a pattern.
pub enum Sample {
    End(u8),
    Bar(u8),
    Pattern(u8),
}
pub fn sample(painter: &Painter, rect: Rect, what: Sample, color: Color32) {
    let c = rect.center();
    match what {
        Sample::End(code) => end_shape(painter, c, 5., 6., code, color, 0),
        Sample::Bar(code) => {
            if let Some((a, b)) = middle_extent(code, -5., 5.) {
                painter.rect_filled(Rect::from_min_max(Pos2::new(rect.left() + 2., c.y + a), Pos2::new(rect.right() - 2., c.y + b)), 0., color);
            }
        }
        Sample::Pattern(code) => fill(painter, Rect::from_center_size(c, Vec2::new(rect.width() - 4., 10.)), 0., code, color),
    }
}

/// A drop-down of the standard codes, each drawn as its picture beside its code (names its list items by code alone).
pub fn code_combo(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, name: &str, codes: &[u8], value: &mut u8, what: fn(u8) -> Sample, words: fn(u8) -> &'static str, color: Color32) -> egui::Response {
    // r18: the box and its picture are one cell, so a grid of them (Bars > Bar Style: Start, Bar, Finish) keeps its columns.
    ui.horizontal(|ui| code_combo_cell(ui, salt, name, codes, value, what, words, color)).inner
}

fn code_combo_cell(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, name: &str, codes: &[u8], value: &mut u8, what: fn(u8) -> Sample, words: fn(u8) -> &'static str, color: Color32) -> egui::Response {
    let current = *value;
    // r18 (window rule 11: a picture value shows its picture, never its code number): the box shows the chosen shape or
    // pattern drawn inside it, as the reference's does, and the list each choice's picture with its name.
    let response = egui::ComboBox::from_id_salt(salt)
.width(72.)
.selected_text("")
.show_ui(ui, |ui| {
            for &code in codes {
                let r = ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(26., 16.), egui::Sense::hover());
                    sample(ui.painter(), rect, what(code), color);
                    ui.selectable_value(value, code, told(words(code)))
                });
                let _ = r;
            }
        })
.response
.accessible_name(told(name))
.on_hover_text(format!("{name}: {}", words(*value)));
    // The chosen picture inside the box, left of its arrow.
    let arrow = ui.spacing().icon_width + ui.spacing().button_padding.x;
    let inside = egui::Rect::from_min_max(response.rect.min + Vec2::new(4., 2.), response.rect.max - Vec2::new(arrow + 4., 2.));
    sample(ui.painter(), inside, what(*value), color);
    let mut response = response;
    if *value != current {
        response.mark_changed();
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_shapes_sit_where_reference_built_in_layouts_use_them() {
        assert_eq!(middle_extent(1, -5., 5.), Some((-5., 5.)), "the full bar is the lane, as before");
        let (a, b) = middle_extent(4, -5., 5.).unwrap();
        assert!(a > 0. && b == 5., "4 (float, baselines) is thin at the bottom");
        let (a, b) = middle_extent(2, -5., 5.).unwrap();
        assert!(a == -5. && b < 0., "2 (summary) is thin at the top");
        let (a, b) = middle_extent(5, -5., 5.).unwrap();
        assert!(a > -5. && b < 5. && (a + b).abs() < 1e-4, "5 (level of effort, % complete) runs through the middle");
        assert_eq!(middle_extent(0, -5., 5.), None);
        for code in sam_domain::layouts::COMPAT_END_SHAPES {
            assert_ne!(end_shape_words(code), "Shape", "every endpoint code has a picture: {code}");
        }
        for code in sam_domain::layouts::COMPAT_PATTERNS {
            assert_ne!(pattern_words(code), "Pattern", "{code}");
        }
    }
}
