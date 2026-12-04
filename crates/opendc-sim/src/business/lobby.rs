//! The lobby: a room the player marks, furnished with amenities, which big
//! clients see when they tour the site before they sign.

use opendc_data::Registry;
use opendc_data::geom::Tile;

use super::Business;
use crate::campus::Campus;
use crate::plant::room_of;
use crate::{CommandError as E, Money};

/// The tour score that counts at most.
pub const FULL_SCORE: u32 = 100;
/// Points added to a client's chance to sign, in percent, at a full score.
pub const MOST_TOUR_POINTS: u32 = 25;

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
    pub fn tour_score(&self, registry: &Registry, campus: &Campus) -> u32 {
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

    /// Points added to a touring client's chance to sign, in percent.
    pub fn tour_points(&self, registry: &Registry, campus: &Campus) -> u32 {
        self.tour_score(registry, campus) * MOST_TOUR_POINTS / FULL_SCORE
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
