//! The weather in the bottom bar, and the temperature beside the pointer on
//! the heat map.

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Hud, Info, STATUS_HEIGHT, World};
use crate::locale::{degrees, temperature, temperature_rise};

/// The days ahead that the bar shows.
const DAYS_AHEAD: u16 = 3;
/// Space kept between the parts of the bar.
const GAP: i32 = 10;

/// How much of the weather there is room for: each shows less than the one
/// before.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Everything,
    WithoutDays,
    NowOnly,
}

impl Hud {
    /// Draws the weather from `left` in the bottom bar and returns where it
    /// ends. It gives up the days ahead, and then the heat wave, to leave
    /// `wanted` pixels before `right` for a message in the middle.
    pub(super) fn weather_line(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        (left, right): (i32, i32),
        wanted: i32,
        y: i32,
    ) -> i32 {
        let (registry, game) = (world.registry, world.real);
        let now = temperature(game.outside_temperature(registry));
        let now = self.strings.with("ui.weather.now", &now);
        let days: Vec<String> = (1..=DAYS_AHEAD)
            .map(|ahead| {
                let (low, high) = game.outlook(registry, ahead);
                format!("{}/{}", degrees(high), degrees(low))
            })
            .collect();
        let days = self.strings.with("ui.weather.next_days", &days.join("  "));
        let today = game.day_number();
        let wave = game.weather().forecast(today).next().map(|wave| {
            if wave.on(today) {
                self.strings.get("ui.weather.wave_now")
            } else {
                let wait = (wave.from_day - today).to_string();
                self.strings.with("ui.weather.wave_in", &wait)
            }
        });
        let parts = |detail: Detail| {
            let mut parts = vec![(now.as_str(), theme::TEXT)];
            if detail == Detail::Everything {
                parts.push((days.as_str(), theme::TEXT_SOFT));
            }
            if detail != Detail::NowOnly
                && let Some(wave) = &wave
            {
                parts.push((wave.as_str(), theme::WARNING));
            }
            parts
        };
        let width = |pass: &Pass<'_>, detail| {
            let parts = parts(detail);
            let text: i32 = parts.iter().map(|(t, _)| pass.font().width(t)).sum();
            text + GAP * (parts.len() as i32 - 1)
        };
        let detail = [Detail::Everything, Detail::WithoutDays]
            .into_iter()
            .find(|&d| left + width(pass, d) + wanted <= right)
            .unwrap_or(Detail::NowOnly);
        let end = left + width(pass, detail);

        let mut tip = vec![self.strings.get("ui.weather.help")];
        if let Some(wave) = game.weather().forecast(today).next() {
            let rise = temperature_rise(wave.extra);
            tip.push(self.strings.with("ui.weather.wave_help", &rise));
        }
        let region = Rect::new(left, y - 3, end - left, STATUS_HEIGHT - 2);
        pass.region(WidgetId("status.weather", 0), region, &tip.join(" "));

        let mut x = left;
        for (text, color) in parts(detail) {
            pass.text(x, y, text, color);
            x += pass.font().width(text) + GAP;
        }
        end
    }

    /// On the heat map, the temperature of the tile under the pointer, below
    /// it.
    pub(super) fn heat_label(&self, pass: &mut Pass<'_>, info: &Info, world: &World<'_>) {
        let (true, Some(tile), Some((x, y))) = (info.heat, info.tile, info.pointer) else {
            return;
        };
        if world.game.campus().floor(tile).is_none() {
            return;
        }
        let text = temperature(world.game.plant().air_at(tile));
        let (width, height) = pass.screen();
        let w = pass.font().width(&text) + 6;
        let x = (x - w / 2).clamp(1, (width - w - 1).max(1));
        // Under a tool's price, if there is one.
        let below = if info.quote.is_some() { 27 } else { 14 };
        let y = (y + below).min(height - STATUS_HEIGHT - 14);
        pass.fill(Rect::new(x - 1, y - 1, w + 2, 13), theme::OUTLINE);
        pass.fill(Rect::new(x, y, w, 11), theme::TOOLTIP);
        pass.text(x + 3, y + 2, &text, theme::TEXT);
    }
}
