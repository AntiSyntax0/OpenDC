//! The lobby: a room the player marks, furnished with amenities, which big
//! clients see when they tour the site before they sign.

use opendc_data::Registry;
use opendc_data::geom::Tile;

use super::Business;
use crate::campus::Campus;
use crate::plant::{DUST_LIMIT, Plant, room_of};
use crate::{CommandError as E, Money};

/// The tour score that counts at most.
pub const FULL_SCORE: u32 = 100;
/// Points added to a client's chance to sign, in percent, at a full score.
pub const MOST_TOUR_POINTS: u32 = 25;
/// Tidiness lost for each server clogged with dust,
const DUSTY_POINTS: u32 = 3;
/// each failed cable still in place,
const CABLE_POINTS: u32 = 4;
/// each piece of equipment more than a week behind with its upkeep,
const NEGLECT_POINTS: u32 = 5;
/// and each piece of lobby furniture still being built. A store fuller than
/// this percent loses a point for each percent more, up to the most.
const BUILDING_POINTS: u32 = 10;
const CROWDED_PERCENT: u32 = 80;
const MOST_CROWDED_POINTS: u32 = 20;

/// How tidy the site is, and why not tidier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tidiness {
    /// From 0 to [`FULL_SCORE`].
    pub score: u32,
    /// Servers clogged with dust.
    pub dusty: u32,
    /// Failed cables still in place.
    pub failed_cables: u32,
    /// Equipment more than a week behind with its upkeep.
    pub neglected: u32,
    /// Whether the store is overflowing.
    pub crowded: bool,
    /// Lobby furniture still being built.
    pub building: u32,
}

impl Business {
    /// A tile of the room marked as the lobby.
    pub fn lobby(&self) -> Option<Tile> {
        self.lobby
    }

    pub(crate) fn mark_lobby(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        tile: Option<Tile>,
    ) -> Result<(), E> {
        if let Some(tile) = tile
            && room_of(registry, campus, tile).is_empty()
        {
            return Err(E::NothingToDo);
        }
        self.lobby = tile;
        Ok(())
    }

    /// What the amenities in the lobby add up to, from 0 to [`FULL_SCORE`].
    pub fn amenity_score(&self, registry: &Registry, campus: &Campus) -> u32 {
        let Some(tile) = self.lobby else {
            return 0;
        };
        let points: u32 = room_of(registry, campus, tile)
            .into_iter()
            .filter_map(|at| campus.shelf(at).filter(|s| s.todo == 0))
            .filter_map(|shelf| registry.shelving.get(&shelf.kind))
            .map(|entry| u32::from(entry.spec.amenity))
            .sum();
        points.min(FULL_SCORE)
    }

    /// How tidy the site looks to a visitor, from 0 to [`FULL_SCORE`], and
    /// what takes away from it.
    pub fn tidiness(&self, registry: &Registry, site: (&Plant, &Campus), now: u64) -> Tidiness {
        let (plant, campus) = site;
        let dusty = plant
            .gear()
            .filter(|(_, g)| g.installed && g.health.dust >= DUST_LIMIT)
            .count() as u32;
        let failed_cables = plant.failed_cables().count() as u32;
        let neglected = self.count_behind(registry, plant, campus, now);
        // The store spills over into the corridors as it fills.
        let room = plant.store_capacity(registry, campus).max(1);
        let crowded = (plant.stored_room(registry) * 100 / room).saturating_sub(CROWDED_PERCENT);
        let building = self.lobby.map_or(0, |tile| {
            room_of(registry, campus, tile)
                .into_iter()
                .filter(|&at| campus.shelf(at).is_some_and(|s| s.todo > 0))
                .count() as u32
        });
        let lost = dusty * DUSTY_POINTS
            + failed_cables * CABLE_POINTS
            + neglected * NEGLECT_POINTS
            + crowded.min(MOST_CROWDED_POINTS)
            + building * BUILDING_POINTS;
        Tidiness {
            score: FULL_SCORE.saturating_sub(lost),
            dusty,
            failed_cables,
            neglected,
            crowded: crowded > 0,
            building,
        }
    }

    /// The lobby's score on a tour, from 0 to [`FULL_SCORE`]: the amenities,
    /// counted in full on a spotless site and at half on the untidiest.
    pub fn tour_score(&self, registry: &Registry, site: (&Plant, &Campus), now: u64) -> u32 {
        let amenities = self.amenity_score(registry, site.1);
        let tidy = self.tidiness(registry, site, now).score;
        amenities * (FULL_SCORE + tidy) / (2 * FULL_SCORE)
    }

    /// Points added to a touring client's chance to sign, in percent.
    pub fn tour_points(&self, registry: &Registry, site: (&Plant, &Campus), now: u64) -> u32 {
        self.tour_score(registry, site, now) * MOST_TOUR_POINTS / FULL_SCORE
    }

    /// What all the amenities cost a month to keep, wherever they stand.
    pub(super) fn amenity_monthly(&self, registry: &Registry, campus: &Campus) -> Money {
        let units: i64 = campus
            .shelves()
            .filter(|(_, shelf)| shelf.todo == 0)
            .filter_map(|(_, shelf)| registry.shelving.get(&shelf.kind))
            .filter(|entry| entry.spec.amenity > 0 || entry.spec.comfort > 0)
            .map(|entry| entry.spec.monthly)
            .sum();
        Money::from_units(units)
    }
}
