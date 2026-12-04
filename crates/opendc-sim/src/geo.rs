//! Distances between places on the map, in whole kilometres, and what they
//! mean for how long a message takes. No floating point: the world is treated
//! as flat over the span between two places, with its east-west scale shrunk
//! toward the poles, which is near enough for a game.

use opendc_data::defs::Place;
use opendc_data::{Id, Registry};

use crate::Rng;

/// The cosine of a latitude in whole percent, for every five degrees from the
/// equator to the pole.
const COSINE: [i64; 19] = [
    100, 100, 98, 97, 94, 91, 87, 82, 77, 71, 64, 57, 50, 42, 34, 26, 17, 9, 0,
];

/// A place that is this near is at the same site, for all that matters.
pub const NEAR_KM: u32 = 50;
/// Sites that are further apart than this are far enough that one disaster
/// will not take both.
pub const APART_KM: u32 = 300;

/// How far apart two places are.
pub fn distance_km(a: &Place, b: &Place) -> u32 {
    let (lat_a, lat_b) = (i64::from(a.lat_tenths), i64::from(b.lat_tenths));
    let (lon_a, lon_b) = (i64::from(a.lon_tenths), i64::from(b.lon_tenths));
    let across = (lon_a - lon_b).abs();
    let across = across.min(3600 - across);
    let up = (lat_a - lat_b).abs();
    let middle = ((lat_a + lat_b) / 20).unsigned_abs().min(90) as usize;
    let east = across * 111 / 10 * COSINE[middle / 5] / 100;
    let north = up * 111 / 10;
    let squares = (east * east + north * north) as u64;
    u32::try_from(squares.isqrt()).unwrap_or(u32::MAX)
}

/// How long a round trip takes over fibre that does not run straight, in
/// milliseconds.
pub fn latency_ms(km: u32) -> u32 {
    3 + km * 3 / 200
}

/// The distance between two of the registry's places, if both are.
pub fn between(registry: &Registry, a: &Id, b: &Id) -> Option<u32> {
    let a = &registry.place.get(a)?.spec;
    let b = &registry.place.get(b)?.spec;
    Some(distance_km(a, b))
}

/// Where a client of a site in `here` is: most are near, some far.
pub fn roll_home(registry: &Registry, here: Option<&Id>, rng: &mut Rng) -> Option<Id> {
    let here = registry.place.get(here?)?;
    let roll = rng.below(100);
    let near = |id: &&Id| {
        let place = &registry.place[*id].spec;
        if roll < 55 {
            place.country == here.spec.country
        } else if roll < 85 {
            place.continent == here.spec.continent
        } else {
            true
        }
    };
    let candidates: Vec<&Id> = registry.place.keys().filter(near).collect();
    let pick = rng.below(u32::try_from(candidates.len()).ok()?.max(1)) as usize;
    candidates.get(pick).map(|&id| id.clone())
}

/// What a link between two sites costs to put in and a month to keep, in
/// whole currency units, where lines are as usual. Places that are better
/// connected pay less.
pub fn link_prices(a: &Place, b: &Place) -> (i64, i64) {
    let km = i64::from(distance_km(a, b));
    let connected = (i64::from(a.network_percent) + i64::from(b.network_percent)) / 2;
    let connected = connected.max(10);
    let install = (2_000 + km * 2) * 100 / connected;
    let monthly = (300 + km / 2) * 100 / connected;
    (install, monthly)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(lat: i16, lon: i16) -> Place {
        use opendc_data::defs::{Continent, Hazards, Weather};
        Place {
            continent: Continent::Europe,
            area: "x".into(),
            cloud: String::new(),
            country: "XX".into(),
            standard: "base:region/eu".parse().unwrap(),
            lat_tenths: lat,
            lon_tenths: lon,
            land_percent: 100,
            power_percent: 100,
            wage_percent: 100,
            tax_percent: 0,
            network_percent: 100,
            climate: Weather::default(),
            hazards: Hazards::default(),
        }
    }

    #[test]
    fn known_distances_are_about_right() {
        // New York to London is about 5570 km.
        let ny = spot(407, -740);
        let london = spot(515, -1);
        let km = distance_km(&ny, &london);
        assert!((5200..=6100).contains(&km), "{km}");
        // Sydney to Auckland about 2150 km.
        let km = distance_km(&spot(-339, 1512), &spot(-368, 1748));
        assert!((1900..=2500).contains(&km), "{km}");
        // Across the date line is short.
        let km = distance_km(&spot(0, 1790), &spot(0, -1790));
        assert!(km < 300, "{km}");
        assert_eq!(distance_km(&ny, &ny), 0);
    }

    #[test]
    fn farther_is_slower() {
        assert!(latency_ms(100) < latency_ms(5000));
        assert!(latency_ms(5500) > 80);
    }
}
