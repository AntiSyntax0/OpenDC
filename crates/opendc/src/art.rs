//! Turns the sprites of the loaded mods into a texture atlas.

use std::collections::BTreeMap;

use anyhow::Result;
use opendc_data::{Id, Registry};
use opendc_render::iso::Axis;
use opendc_render::rack::Side;
use opendc_render::{Atlas, AtlasBuilder, Frame, Image, Rgba, SpriteId};
use opendc_ui::{Font, Glyph, Skin};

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

/// Toolbar icons.
#[derive(Clone, Copy)]
pub struct Icons {
    pub pause: SpriteId,
    pub speeds: [SpriteId; 3],
    pub catalog: SpriteId,
    pub mods: SpriteId,
    pub settings: SpriteId,
    pub rotate_left: SpriteId,
    pub rotate_right: SpriteId,
    pub zoom_in: SpriteId,
    pub zoom_out: SpriteId,
    pub walls: SpriteId,
    pub day_night: SpriteId,
}

const ICON_NAMES: [&str; 13] = [
    "pause",
    "speed_1",
    "speed_2",
    "speed_3",
    "catalog",
    "mods",
    "settings",
    "rotate_left",
    "rotate_right",
    "zoom_in",
    "zoom_out",
    "walls",
    "day_night",
];

/// The sprites the interface draws with.
pub struct Interface {
    pub skin: Skin,
    pub icons: Icons,
}

/// Characters for which any mod has a `glyph_XXXX` sprite.
fn glyph_sprites(registry: &Registry) -> BTreeMap<char, Id> {
    let mut found = BTreeMap::new();
    // The base game comes last, so that it wins over other mods' additions;
    // they change base glyphs by patching them.
    let (base, others): (Vec<&Id>, Vec<&Id>) = registry
        .sprite
        .keys()
        .partition(|id| id.to_string().starts_with("base:"));
    for id in others.into_iter().chain(base) {
        let text = id.to_string();
        let character = text
            .rsplit_once('/')
            .and_then(|(_, name)| name.strip_prefix("glyph_"))
            .and_then(|code| u32::from_str_radix(code, 16).ok())
            .and_then(char::from_u32);
        if let Some(character) = character {
            found.insert(character, id.clone());
        }
    }
    found
}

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
        self.get_id(&format!("base:sprite/{name}"))
    }

    fn get_id(&mut self, id: &str) -> usize {
        if let Some(&index) = self.found.get(id) {
            return index;
        }
        let sprite = id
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
            self.missing.push(id.to_owned());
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
        self.found.insert(id.to_owned(), self.images.len() - 1);
        self.images.len() - 1
    }
}

pub struct Art {
    pub atlas: Atlas,
    pub sprites: Sprites,
    pub interface: Interface,
    /// IDs of sprites the game needs that no mod provides.
    pub missing: Vec<String>,
}

pub fn build(registry: &Registry) -> Result<Art> {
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

    let icons: [usize; 13] = ICON_NAMES.map(|name| loader.get(&format!("icon_{name}")));
    // Every character of ASCII, and whatever else mods provide glyphs for.
    let mut glyph_ids = glyph_sprites(registry);
    for c in ' '..='~' {
        glyph_ids.entry(c).or_insert_with(|| {
            format!("base:sprite/glyph_{:04x}", u32::from(c))
                .parse()
                .expect("a valid ID")
        });
    }
    let glyphs: Vec<(char, usize)> = glyph_ids
        .iter()
        .map(|(&c, id)| (c, loader.get_id(&id.to_string())))
        .collect();
    // A plain white pixel for filling rectangles. It is not up to mods.
    let mut white = Image::new(1, 1);
    white.put(0, 0, [255; 4]);
    loader.images.push(white);
    loader.anchors.push([0, 0]);
    let white = loader.images.len() - 1;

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
    let [
        pause,
        speed_1,
        speed_2,
        speed_3,
        catalog,
        mods,
        settings,
        rest @ ..,
    ] = icons.map(|i| ids[i]);
    let [
        rotate_left,
        rotate_right,
        zoom_in,
        zoom_out,
        walls,
        day_night,
    ] = rest;
    let glyphs: BTreeMap<char, Glyph> = glyphs
        .into_iter()
        .map(|(c, i)| {
            let glyph = Glyph {
                sprite: ids[i],
                width: loader.images[i].width() as i32,
            };
            (c, glyph)
        })
        .collect();
    let fallback = glyphs[&'?'];
    let interface = Interface {
        skin: Skin {
            white: ids[white],
            font: Font::new(glyphs, fallback),
        },
        icons: Icons {
            pause,
            speeds: [speed_1, speed_2, speed_3],
            catalog,
            mods,
            settings,
            rotate_left,
            rotate_right,
            zoom_in,
            zoom_out,
            walls,
            day_night,
        },
    };
    Ok(Art {
        atlas,
        sprites,
        interface,
        missing: loader.missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods;

    #[test]
    fn mods_can_add_letters_to_the_font() {
        let mut registry = mods::load_bundled().unwrap().0.registry;
        let wide: Id = "base:sprite/glyph_004d".parse().unwrap();
        let added: Id = "my_mod:sprite/glyph_00fc".parse().unwrap();
        let entry = registry.sprite[&wide].clone();
        registry.sprite.insert(added, entry);
        let font = build(&registry).unwrap().interface.skin.font;
        assert_eq!(font.glyph('\u{fc}').width, font.glyph('M').width);
        // Anything else without a glyph shows as a question mark.
        assert_eq!(font.glyph('\u{4e00}').sprite, font.glyph('?').sprite);
    }

    #[test]
    fn the_base_mod_has_every_sprite_the_game_draws() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let art = build(&registry).unwrap();
        assert_eq!(art.missing, Vec::<String>::new());
    }

    #[test]
    fn missing_sprites_do_not_stop_the_game() {
        let art = build(&Registry::default()).unwrap();
        assert!(art.missing.contains(&"base:sprite/floor".to_owned()));
    }
}
