//! The world map: a flat map of the land, where the company's sites are and
//! where more land can be bought. Picking a continent, then a state or
//! country, then a city, ends at a common data center region and city, such as
//! "Orlando, FL (US East)".

use opendc_data::defs::{Continent, Place};
use opendc_data::{Id, Registry};
use opendc_render::Rgba;
use opendc_sim::disaster::{HAZARDS, key as hazard_key, rate};
use opendc_sim::{Command, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::locale::{money_in, temperature};

/// The size of the squares the map is drawn in, in pixels.
const CELL: i32 = 2;
/// The width of the panel beside the map.
const PANEL: i32 = 190;
const SEA: Rgba = [0x2c, 0x4c, 0x7c, 255];
const GRID: Rgba = [0x34, 0x58, 0x8c, 255];
const LAND: Rgba = [0x5c, 0x84, 0x48, 255];
const GOLD: Rgba = [0xf8, 0xd8, 0x48, 255];
const ORANGE: Rgba = [0xe0, 0x88, 0x28, 255];
const WHITE: Rgba = [0xfc, 0xfc, 0xf4, 255];

pub const CONTINENTS: [Continent; 6] = [
    Continent::NorthAmerica,
    Continent::SouthAmerica,
    Continent::Europe,
    Continent::Africa,
    Continent::Asia,
    Continent::Oceania,
];

pub fn continent_key(continent: Continent) -> &'static str {
    match continent {
        Continent::NorthAmerica => "north_america",
        Continent::SouthAmerica => "south_america",
        Continent::Europe => "europe",
        Continent::Africa => "africa",
        Continent::Asia => "asia",
        Continent::Oceania => "oceania",
    }
}

#[derive(Debug, Default)]
pub struct MapState {
    continent: Option<Continent>,
    area: Option<String>,
    selected: Option<Id>,
}

impl MapState {
    /// Forgets what was picked, for a new game.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What a marker on the map stands for.
#[derive(Clone, Debug)]
enum Target {
    Continent(Continent),
    Area(String),
    Place(Id),
}

struct Marker {
    at: (i32, i32),
    label: String,
    tip: String,
    target: Target,
    /// The company has a site in it.
    owned: bool,
}

/// How the land is laid onto the screen.
struct Projection {
    rect: Rect,
    center: (i32, i32),
    /// Tenths of a degree, in thousandths, for each pixel.
    scale: i64,
}

impl Projection {
    fn new(rect: Rect, (west, east, south, north): (i32, i32, i32, i32)) -> Self {
        let across = i64::from(east - west).max(1) * 1000;
        let up = i64::from(north - south).max(1) * 1000;
        let scale = ((across + i64::from(rect.w) - 1) / i64::from(rect.w))
            .max((up + i64::from(rect.h) - 1) / i64::from(rect.h))
            .max(1);
        Self {
            rect,
            center: ((west + east) / 2, (south + north) / 2),
            scale,
        }
    }

    fn point(&self, lon: i32, lat: i32) -> (i32, i32) {
        let x = i64::from(lon - self.center.0) * 1000 / self.scale;
        let y = i64::from(lat - self.center.1) * 1000 / self.scale;
        (
            self.rect.x + self.rect.w / 2 + x as i32,
            self.rect.y + self.rect.h / 2 - y as i32,
        )
    }

    fn place(&self, place: &Place) -> (i32, i32) {
        self.point(i32::from(place.lon_tenths), i32::from(place.lat_tenths))
    }
}

/// West, east, south and north of what the map shows, in tenths of a degree.
fn bounds(registry: &Registry, state: &MapState) -> (i32, i32, i32, i32) {
    let Some(continent) = state.continent else {
        return (-1800, 1800, -580, 840);
    };
    let (mut west, mut east, mut south, mut north) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for entry in registry.place.values() {
        let place = &entry.spec;
        if place.continent != continent || state.area.as_ref().is_some_and(|a| *a != place.area) {
            continue;
        }
        let (lon, lat) = (i32::from(place.lon_tenths), i32::from(place.lat_tenths));
        west = west.min(lon);
        east = east.max(lon);
        south = south.min(lat);
        north = north.max(lat);
    }
    if west > east {
        return (-1800, 1800, -580, 840);
    }
    let pad = if state.area.is_some() { 40 } else { 120 };
    let least = if state.area.is_some() { 200 } else { 500 };
    let (cx, cy) = ((west + east) / 2, (south + north) / 2);
    let half_across = ((east - west) / 2 + pad).max(least / 2);
    let half_up = ((north - south) / 2 + pad).max(least / 4);
    (
        cx - half_across,
        cx + half_across,
        cy - half_up,
        cy + half_up,
    )
}

/// Fills a shape of land in squares, by crossing it with lines of squares.
fn fill_land(pass: &mut Pass<'_>, view: Rect, projection: &Projection, points: &[[i16; 2]]) {
    let corners: Vec<(i32, i32)> = points
        .iter()
        .map(|p| projection.point(i32::from(p[0]), i32::from(p[1])))
        .collect();
    let (Some(top), Some(bottom)) = (
        corners.iter().map(|c| c.1).min(),
        corners.iter().map(|c| c.1).max(),
    ) else {
        return;
    };
    if bottom < view.y || top > view.bottom() {
        return;
    }
    let mut y = view.y + (top.max(view.y) - view.y) / CELL * CELL;
    let mut crossings: Vec<i32> = Vec::new();
    while y < bottom.min(view.bottom()) {
        let sample = y + CELL / 2;
        crossings.clear();
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            if (a.1 <= sample) != (b.1 <= sample) {
                let run = i64::from(sample - a.1) * i64::from(b.0 - a.0) / i64::from(b.1 - a.1);
                crossings.push(a.0 + run as i32);
            }
        }
        crossings.sort_unstable();
        for pair in crossings.as_chunks::<2>().0 {
            let (from, to) = (pair[0].max(view.x), pair[1].min(view.right()));
            if to > from {
                pass.fill(
                    Rect::new(from, y, to - from, CELL.min(view.bottom() - y)),
                    LAND,
                );
            }
        }
        y += CELL;
    }
}

fn mean(values: impl Iterator<Item = i32>) -> i32 {
    let (sum, count) = values.fold((0, 0), |(s, n), v| (s + v, n + 1));
    if count == 0 { 0 } else { sum / count }
}

impl Hud {
    /// The name of a city and the cloud region it belongs to.
    pub(super) fn place_name(registry: &Registry, id: &Id) -> String {
        match registry.place.get(id) {
            Some(entry) if !entry.spec.cloud.is_empty() => {
                format!("{} ({})", entry.name, entry.spec.cloud)
            }
            Some(entry) => entry.name.clone(),
            None => id.to_string(),
        }
    }

    /// What the markers on the map are, for what is in view.
    fn markers(&self, world: &World<'_>, projection: &Projection) -> Vec<Marker> {
        let registry = world.registry;
        let state = &self.map;
        let sites = world.real.sites();
        let owned: Vec<&Id> = sites
            .list()
            .iter()
            .filter_map(|s| s.place.as_ref())
            .collect();
        let mut found: Vec<Marker> = Vec::new();
        let places = registry.place.iter();
        match (state.continent, &state.area) {
            (None, _) => {
                for continent in CONTINENTS {
                    let here: Vec<_> = places
                        .clone()
                        .filter(|(_, e)| e.spec.continent == continent)
                        .collect();
                    if here.is_empty() {
                        continue;
                    }
                    let lon = mean(here.iter().map(|(_, e)| i32::from(e.spec.lon_tenths)));
                    let lat = mean(here.iter().map(|(_, e)| i32::from(e.spec.lat_tenths)));
                    let name = self
                        .strings
                        .get(&format!("ui.continent.{}", continent_key(continent)));
                    let count = here.len().to_string();
                    found.push(Marker {
                        at: projection.point(lon, lat),
                        label: name.clone(),
                        tip: self
                            .strings
                            .with("ui.map.cities", &count)
                            .replacen("{}", &name, 1),
                        target: Target::Continent(continent),
                        owned: here.iter().any(|(id, _)| owned.contains(id)),
                    });
                }
            }
            (Some(continent), None) => {
                let mut areas: Vec<(&str, Vec<(&Id, &Place)>)> = Vec::new();
                for (id, entry) in places.filter(|(_, e)| e.spec.continent == continent) {
                    let area = entry.spec.area.as_str();
                    match areas.iter_mut().find(|(name, _)| *name == area) {
                        Some((_, list)) => list.push((id, &entry.spec)),
                        None => areas.push((area, vec![(id, &entry.spec)])),
                    }
                }
                for (area, list) in areas {
                    let lon = mean(list.iter().map(|(_, p)| i32::from(p.lon_tenths)));
                    let lat = mean(list.iter().map(|(_, p)| i32::from(p.lat_tenths)));
                    let at = projection.point(lon, lat);
                    let is_owned = list.iter().any(|(id, _)| owned.contains(id));
                    if let [(id, place)] = list.as_slice() {
                        found.push(self.place_marker(world, id, place, projection, is_owned));
                    } else {
                        let count = list.len().to_string();
                        found.push(Marker {
                            at,
                            label: area.to_owned(),
                            tip: format!(
                                "{area}: {}",
                                self.strings.with("ui.map.n_cities", &count)
                            ),
                            target: Target::Area(area.to_owned()),
                            owned: is_owned,
                        });
                    }
                }
            }
            (Some(continent), Some(area)) => {
                for (id, entry) in places {
                    if entry.spec.continent == continent && entry.spec.area == *area {
                        let is_owned = owned.contains(&id);
                        found.push(self.place_marker(world, id, &entry.spec, projection, is_owned));
                    }
                }
            }
        }
        found
    }

    fn place_marker(
        &self,
        world: &World<'_>,
        id: &Id,
        place: &Place,
        projection: &Projection,
        owned: bool,
    ) -> Marker {
        let name = world.registry.place.get(id).map_or("", |e| e.name.as_str());
        Marker {
            at: projection.place(place),
            label: name.to_owned(),
            tip: Self::place_name(world.registry, id),
            target: Target::Place(id.clone()),
            owned,
        }
    }

    pub(super) fn map_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.map");
        let area = pass.window(Screen::Map.id(), &title, theme::TITLE_BLUE);
        let picking = pass.windows().contains(&Screen::NewGame.id());

        // Where the view is, as buttons that go back up.
        let mut x = area.x;
        let world_name = self.strings.get("ui.map.world");
        let crumb = |pass: &mut Pass<'_>, x: &mut i32, label: &str, id: u32, on: bool| {
            let w = pass.font().width(label) + 14;
            let hit = pass.button(
                WidgetId("map.crumb", id),
                Rect::new(*x, area.y, w, 16),
                label,
                on,
                "",
            );
            *x += w + 2;
            hit
        };
        if crumb(pass, &mut x, &world_name, 0, self.map.continent.is_none()) {
            (self.map.continent, self.map.area) = (None, None);
        }
        if let Some(continent) = self.map.continent {
            let name = self
                .strings
                .get(&format!("ui.continent.{}", continent_key(continent)));
            if crumb(pass, &mut x, &name, 1, self.map.area.is_none()) {
                self.map.area = None;
            }
        }
        if let Some(area_name) = self.map.area.clone() {
            crumb(pass, &mut x, &area_name, 2, true);
        }
        let hint = self.strings.get(if picking {
            "ui.map.pick_start"
        } else {
            "ui.map.help"
        });
        let hint = pass.font().fit(&hint, area.right() - x - 4);
        pass.text(x + 4, area.y + 5, &hint, theme::TEXT_SOFT);

        let view = Rect::new(area.x, area.y + 20, area.w - PANEL - 4, area.h - 20);
        pass.fill(view, SEA);
        let projection = Projection::new(view, bounds(world.registry, &self.map));
        // Lines every thirty degrees.
        for lon in (-1800..=1800).step_by(300) {
            let (x, _) = projection.point(lon, 0);
            if x > view.x && x < view.right() {
                pass.fill(Rect::new(x, view.y, 1, view.h), GRID);
            }
        }
        for lat in (-600..=900).step_by(300) {
            let (_, y) = projection.point(0, lat);
            if y > view.y && y < view.bottom() {
                pass.fill(Rect::new(view.x, y, view.w, 1), GRID);
            }
        }
        for land in world.registry.landmass.values() {
            fill_land(pass, view, &projection, &land.spec.points);
        }
        pass.fill(Rect::new(view.x, view.y, view.w, 1), theme::OUTLINE);
        pass.fill(
            Rect::new(view.x, view.bottom() - 1, view.w, 1),
            theme::OUTLINE,
        );

        // Markers, and their names where there is room.
        let markers = self.markers(world, &projection);
        let mut taken: Vec<Rect> = Vec::new();
        let mut clicked: Option<Target> = None;
        let mut order: Vec<usize> = (0..markers.len()).collect();
        order.sort_by_key(|&i| {
            let selected = matches!(&markers[i].target, Target::Place(id) if Some(id) == self.map.selected.as_ref());
            (!(markers[i].owned || selected), i)
        });
        for &i in &order {
            let marker = &markers[i];
            let (x, y) = marker.at;
            if !view.contains((x, y)) {
                continue;
            }
            let spot = Rect::new(x - 4, y - 4, 9, 9);
            let (hovered, hit) = pass.region(WidgetId("map.marker", i as u32), spot, &marker.tip);
            if hit {
                clicked = Some(marker.target.clone());
            }
            let selected = matches!(&marker.target, Target::Place(id) if Some(id) == self.map.selected.as_ref());
            let color = match (&marker.target, marker.owned) {
                (_, true) => GOLD,
                (Target::Place(_), false) => WHITE,
                _ => ORANGE,
            };
            let ring = if selected || hovered {
                theme::WARNING
            } else {
                theme::OUTLINE
            };
            pass.fill(spot, ring);
            pass.fill(spot.inset(1), color);
            taken.push(spot);
            let width = pass.font().width(&marker.label);
            let mut label = Rect::new(x + 7, y - 4, width + 2, 9);
            if label.right() > view.right() {
                label.x = x - 7 - label.w;
            }
            let free = view.contains((label.x, label.y))
                && view.contains((label.right(), label.bottom()))
                && taken.iter().all(|t| {
                    label.x >= t.right()
                        || label.right() <= t.x
                        || label.y >= t.bottom()
                        || label.bottom() <= t.y
                });
            if free {
                pass.text_shadowed(label.x + 1, label.y + 1, &marker.label, theme::TEXT_LIGHT);
                taken.push(label);
            }
        }
        match clicked {
            Some(Target::Continent(continent)) => {
                (self.map.continent, self.map.area) = (Some(continent), None);
            }
            Some(Target::Area(name)) => self.map.area = Some(name),
            Some(Target::Place(id)) => {
                if let Some(entry) = world.registry.place.get(&id) {
                    self.map.continent = Some(entry.spec.continent);
                    self.map.area = Some(entry.spec.area.clone());
                }
                self.map.selected = Some(id);
            }
            None => {}
        }

        let panel = Rect::new(view.right() + 4, view.y, PANEL, view.h);
        self.map_panel(pass, world, panel, picking, actions);
    }

    fn map_panel(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        panel: Rect,
        picking: bool,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let strings = &self.strings;
        pass.bevel(panel, theme::WELL, false);
        let inner = panel.inset(4);
        let Some(id) = self.map.selected.clone() else {
            let mut y = inner.y;
            for line in pass.font().wrap(&strings.get("ui.map.nothing"), inner.w) {
                pass.text(inner.x, y, &line, theme::TEXT_SOFT);
                y += 10;
            }
            return;
        };
        let Some(entry) = registry.place.get(&id) else {
            return;
        };
        let place = &entry.spec;
        let mut y = inner.y;
        let mut line = |pass: &mut Pass<'_>, text: &str, color: Rgba| {
            for part in pass.font().wrap(text, inner.w) {
                pass.text(inner.x, y, &part, color);
                y += 10;
            }
        };
        line(pass, &Self::place_name(registry, &id), theme::HEADING);
        let continent = strings.get(&format!("ui.continent.{}", continent_key(place.continent)));
        line(
            pass,
            &format!("{}, {continent}", place.area),
            theme::TEXT_SOFT,
        );
        if let Some(region) = registry.region.get(&place.standard) {
            line(
                pass,
                &strings.with("ui.map.mains", &region.name),
                theme::TEXT,
            );
        }
        let months = place.climate.month_tenths;
        let (cold, warm) = (
            months.iter().min().copied().unwrap_or(0),
            months.iter().max().copied().unwrap_or(0),
        );
        let climate = strings
            .get("ui.map.climate")
            .replacen("{}", &temperature(i32::from(cold) * 100), 1)
            .replacen("{}", &temperature(i32::from(warm) * 100), 1);
        line(pass, &climate, theme::TEXT);
        let costs = strings
            .get("ui.map.costs")
            .replacen("{}", &place.land_percent.to_string(), 1)
            .replacen("{}", &place.power_percent.to_string(), 1)
            .replacen("{}", &place.wage_percent.to_string(), 1)
            .replacen("{}", &place.tax_percent.to_string(), 1);
        line(pass, &costs, theme::TEXT);
        // The worst of what strikes it.
        let mut risks: Vec<(u32, &'static str)> = HAZARDS
            .iter()
            .map(|&h| (rate(&place.hazards, h), hazard_key(h)))
            .filter(|(n, _)| *n > 0)
            .collect();
        risks.sort_by_key(|a| std::cmp::Reverse(a.0));
        if risks.is_empty() {
            line(pass, &strings.get("ui.map.no_risks"), theme::MONEY);
        } else {
            line(pass, &strings.get("ui.map.risks"), theme::TEXT);
            for (n, key) in risks.into_iter().take(4) {
                let name = strings.get(&format!("ui.hazard.{key}"));
                line(pass, &format!("  {name}: {n}"), theme::WARNING);
            }
        }

        let sites = world.real.sites();
        let owned = sites
            .list()
            .iter()
            .find(|s| s.place.as_ref() == Some(&id))
            .map(|s| s.id);
        let button = Rect::new(panel.x + 4, panel.bottom() - 20, panel.w - 8, 16);
        if picking {
            let label = strings.get("ui.map.start_here");
            if pass.button(WidgetId("map.start", 0), button, &label, false, "") {
                self.place = Some(id.clone());
                self.region = place.standard.clone();
                actions.push(Action::Close(Screen::Map));
            }
        } else if let Some(site) = owned {
            let active = sites.active() == site;
            let label = strings.get(if active {
                "ui.map.here"
            } else {
                "ui.map.visit"
            });
            if pass.button(WidgetId("map.visit", 0), button, &label, active, "") && !active {
                actions.push(Action::Issue(Command::SwitchSite { site }));
            }
        } else {
            let price = world.real.plot_price(registry, &id).unwrap_or(Money::ZERO);
            let mut cost = money(price);
            if let Some(local) = money_in(registry, &place.country, price) {
                cost = format!("{cost} / {local}");
            }
            let shown = pass.font().fit(&cost, panel.w - 8);
            pass.text(panel.x + 4, button.y - 12, &shown, theme::MONEY);
            let label = strings.get("ui.map.buy");
            if pass.button(
                WidgetId("map.buy", 0),
                button,
                &label,
                false,
                &strings.get("ui.map.buy.help"),
            ) {
                actions.push(Action::Issue(Command::BuySite {
                    place: id,
                    name: entry.name.clone(),
                }));
            }
        }
    }
}
