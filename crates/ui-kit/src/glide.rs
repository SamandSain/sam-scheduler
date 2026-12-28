//! What moves by itself on the chart goes there where one can see it: a bar whose dates changed, by this person or by somebody else in
//! a live project, and another person's pointer. Without it a bar was suddenly somewhere else and nobody saw which one had moved.
//! Where somebody turned animation off (egui's `animation_time` is 0) everything is in its new place at once.
use eframe::egui;

/// How long one way takes, in seconds.
const TAKES: f64 = 0.45;
/// Not drawn for this long: it comes back in its place, it does not come from where it was.
const FORGOTTEN: f64 = 0.6;

#[derive(Clone, Copy)]
struct Way { from: f64, to: f64, since: f64, seen: f64 }

impl Way {
    fn at(&self, now: f64) -> f64 {
        let part = ((now - self.since) / TAKES).clamp(0., 1.);
        self.from + (self.to - self.from) * (part * part * (3. - 2. * part))
    }
}

/// Where the thing called `id` is drawn now, on its way to `to`. Any unit, but one that zooming and scrolling do not change.
pub(crate) fn glide(ctx: &egui::Context, id: egui::Id, to: f64) -> f64 {
    let now = ctx.input(|i| i.time);
    let still = ctx.global_style().animation_time == 0.;
    let way = ctx.data_mut(|data| {
        let way = data.get_temp_mut_or_insert_with(id, || Way { from: to, to, since: f64::MIN, seen: now });
        if still || now - way.seen > FORGOTTEN { *way = Way { from: to, to, since: f64::MIN, seen: now }; }
        else if (way.to - to).abs() > 0.01 { *way = Way { from: way.at(now), to, since: now, seen: now }; }
        way.seen = now;
        *way
    });
    if now - way.since < TAKES { ctx.request_repaint(); }
    way.at(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ctx: &egui::Context, time: f64, to: f64) -> f64 {
        let mut found = 0.;
        let mut drawn = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| found = glide(ui.ctx(), egui::Id::unique("bar"), to));
        drawn.textures_delta.clear();
        found
    }

    #[test]
    fn it_starts_in_its_place_goes_to_a_new_one_and_stays_there() {
        let ctx = egui::Context::default();
        assert_eq!(at(&ctx, 1., 10.), 10.);
        assert_eq!(at(&ctx, 1.1, 20.), 10.);
        let middle = at(&ctx, 1.325, 20.);
        assert!((14.9..15.1).contains(&middle), "{middle}");
        // Moved again on the way: on from where it is.
        assert!((at(&ctx, 1.326, 0.) - middle).abs() < 0.2);
        assert_eq!(at(&ctx, 1.9, 0.), 0.);
        // Out of sight for a while: at its new place at once.
        assert_eq!(at(&ctx, 5., 50.), 50.);
    }

    #[test]
    fn it_is_there_at_once_where_animation_is_off() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        assert_eq!(at(&ctx, 1., 10.), 10.);
        assert_eq!(at(&ctx, 1.1, 20.), 20.);
    }
}
