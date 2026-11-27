//! Turns the sprites of the loaded mods into a texture atlas.

use std::collections::BTreeMap;

use anyhow::Result;
use opendc_data::{Id, Registry};
use opendc_render::iso::Axis;
use opendc_render::rack::Side;
use opendc_render::{Atlas, AtlasBuilder, Frame, Image, Rgba, SpriteId};

pub const BACKGROUND: Rgba = [0x1c, 0x30, 0x1c, 255];

/// A sprite and the pixel of it that goes on the drawing position.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    id: SpriteId,
    anchor: [i32; 2],
}

impl Placed {
    /// Draws relative to the top corner of a tile at `(x, y)`.
    pub fn draw(self, frame: &mut Frame, (x, y): (i32, i32), tint: Rgba) {
        frame.draw(self.id, x - self.anchor[0], y - self.anchor[1], tint);
    }
}

/// What is installed in a rack, as far as looks go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitKind {
    ServerLff,
    ServerSff,
    ServerNvme,
    ServerGpu,
    Switch,
    Patch,
    Blank,
}

impl UnitKind {
    pub const ALL: [Self; 7] = [
        Self::ServerLff,
        Self::ServerSff,
        Self::ServerNvme,
        Self::ServerGpu,
        Self::Switch,
        Self::Patch,
        Self::Blank,
    ];

    pub fn is_server(self) -> bool {
        matches!(
            self,
            Self::ServerLff | Self::ServerSff | Self::ServerNvme | Self::ServerGpu
        )
    }

    /// Heights in rack units that have art.
    pub fn heights(self) -> &'static [u8] {
        if self.is_server() { &[1, 2, 4] } else { &[1] }
    }

    fn sprite_name(self, rear: bool) -> &'static str {
        match (self, rear) {
            (Self::ServerLff, false) => "front_lff",
            (Self::ServerSff, false) => "front_sff",
            (Self::ServerNvme, false) => "front_nvme",
            (Self::ServerGpu, false) => "front_gpu",
            (Self::Switch, false) => "front_switch",
            (Self::Patch, false) => "front_patch",
            // A blanking panel looks the same from both sides.
            (Self::Blank, _) => "front_blank",
            (Self::Switch, true) => "rear_switch",
            (Self::Patch, true) => "rear_patch",
            (_, true) => "rear_server",
        }
    }
}

/// Which wall sprite to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallLook {
    pub axis: Axis,
    pub low: bool,
    pub door: bool,
}

type UnitKey = (UnitKind, bool, u8, bool);

pub struct Sprites {
    pub grass: [Placed; 3],
    pub concrete: Placed,
    pub asphalt: Placed,
    pub floor: Placed,
    pub highlight: Placed,
    /// Indexed by axis, low and door.
    walls: [Placed; 8],
    pub trees: [Placed; 2],
    pub lamp_post: Placed,
    pub lamp_light: Placed,
    pub lamp_glow: Placed,
    /// Indexed by view-space facing.
    pub racks: [Placed; 4],
    units: BTreeMap<UnitKey, Placed>,
    pub led: Placed,
}

fn wall_index(look: WallLook) -> usize {
    usize::from(look.axis == Axis::Y) * 4 + usize::from(look.low) * 2 + usize::from(look.door)
}

impl Sprites {
    pub fn wall(&self, look: WallLook) -> Placed {
        self.walls[wall_index(look)]
    }

    /// Equipment seen from the front or rear on one side of a rack. `height`
    /// must be one of [`UnitKind::heights`].
    pub fn unit(&self, kind: UnitKind, rear: bool, height: u8, side: Side) -> Placed {
        self.units[&(kind, rear, height, side == Side::Right)]
    }
}

/// Collects the sprites to be packed.
struct Loader<'a> {
    registry: &'a Registry,
    images: Vec<Image>,
    anchors: Vec<[i32; 2]>,
    found: BTreeMap<String, usize>,
    missing: Vec<String>,
}

impl Loader<'_> {
    /// The index of a base sprite. A mod may have removed it, which must not
    /// stop the game, so it then becomes a magenta marker.
    fn get(&mut self, name: &str) -> usize {
        if let Some(&index) = self.found.get(name) {
            return index;
        }
        let sprite = format!("base:sprite/{name}")
            .parse::<Id>()
            .ok()
            .and_then(|id| self.registry.sprite.get(&id));
        let entry = sprite.and_then(|s| {
            let picture = self.registry.image.get(&s.image)?;
            let sheet =
                Image::from_bytes(picture.width(), picture.height(), picture.rgba().to_vec());
            Some((sheet.crop(s.x, s.y, s.width, s.height), s.anchor))
        });
        let (image, anchor) = entry.unwrap_or_else(|| {
            self.missing.push(name.to_owned());
            let mut marker = Image::new(8, 8);
            for y in 0..8 {
                for x in 0..8 {
                    marker.put(x, y, [255, 0, 255, 255]);
                }
            }
            (marker, [4, 0])
        });
        self.images.push(image);
        self.anchors.push(anchor);
        self.found.insert(name.to_owned(), self.images.len() - 1);
        self.images.len() - 1
    }
}

/// Builds the atlas. Also returns the names of any base sprites that are missing.
pub fn build(registry: &Registry) -> Result<(Atlas, Sprites, Vec<String>)> {
    let mut loader = Loader {
        registry,
        images: Vec::new(),
        anchors: Vec::new(),
        found: BTreeMap::new(),
        missing: Vec::new(),
    };
    let mut get = |name: &str| loader.get(name);

    let grass = [get("grass_0"), get("grass_1"), get("grass_2")];
    let [concrete, asphalt, floor, highlight] =
        ["concrete", "asphalt", "floor", "highlight"].map(&mut get);
    let walls: [usize; 8] = std::array::from_fn(|i| {
        let axis = if i & 4 == 0 { "x" } else { "y" };
        let height = if i & 2 == 0 { "full" } else { "low" };
        let kind = if i & 1 == 0 { "wall" } else { "door" };
        get(&format!("{kind}_{axis}_{height}"))
    });
    let trees = [get("tree_broadleaf"), get("tree_conifer")];
    let [lamp_post, lamp_light, lamp_glow, led] =
        ["lamp_post", "lamp_light", "lamp_glow", "led"].map(&mut get);
    let racks: [usize; 4] = std::array::from_fn(|i| get(&format!("rack_{i}")));
    let mut units = Vec::new();
    for kind in UnitKind::ALL {
        for rear in [false, true] {
            for &height in kind.heights() {
                for (right, side) in [(false, "l"), (true, "r")] {
                    let name = format!("unit_{}_{height}u_{side}", kind.sprite_name(rear));
                    units.push(((kind, rear, height, right), get(&name)));
                }
            }
        }
    }

    // Use the smallest atlas that holds everything.
    let mut size = 256;
    let (atlas, ids) = loop {
        let mut builder = AtlasBuilder::default();
        let ids: Vec<SpriteId> = loader
            .images
            .iter()
            .map(|image| builder.add(image.clone()))
            .collect();
        match builder.build(size) {
            Ok(atlas) => break (atlas, ids),
            Err(error) if size >= 4096 => return Err(error),
            Err(_) => size *= 2,
        }
    };
    let placed = |index: usize| Placed {
        id: ids[index],
        anchor: loader.anchors[index],
    };
    let sprites = Sprites {
        grass: grass.map(placed),
        concrete: placed(concrete),
        asphalt: placed(asphalt),
        floor: placed(floor),
        highlight: placed(highlight),
        walls: walls.map(placed),
        trees: trees.map(placed),
        lamp_post: placed(lamp_post),
        lamp_light: placed(lamp_light),
        lamp_glow: placed(lamp_glow),
        racks: racks.map(placed),
        units: units.into_iter().map(|(k, i)| (k, placed(i))).collect(),
        led: placed(led),
    };
    Ok((atlas, sprites, loader.missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods;

    #[test]
    fn the_base_mod_has_every_sprite_the_game_draws() {
        let registry = mods::load_bundled().unwrap().registry;
        let (_, _, missing) = build(&registry).unwrap();
        assert_eq!(missing, Vec::<String>::new());
    }

    #[test]
    fn missing_sprites_do_not_stop_the_game() {
        let (_, _, missing) = build(&Registry::default()).unwrap();
        assert!(missing.contains(&"floor".to_owned()));
    }
}
