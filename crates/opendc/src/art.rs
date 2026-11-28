//! Turns the sprites of the loaded mods into a texture atlas.

use std::collections::BTreeMap;

use anyhow::Result;
use opendc_data::defs::Service;
use opendc_data::geom::Axis;
use opendc_data::{Id, Registry, TRAY_SPRITES, WALL_SPRITES};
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

/// How a cable tray looks: its middle, and a stretch toward each side.
#[derive(Clone, Copy)]
pub struct TrayLook {
    pub hub: Placed,
    /// Toward +x as the view is rotated, then +y, -x and -y.
    pub arms: [Placed; 4],
}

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
    pub build: SpriteId,
    pub utilities: SpriteId,
    pub servers: SpriteId,
    pub new_game: SpriteId,
}

const ICON_NAMES: [&str; 17] = [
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
    "build",
    "utilities",
    "servers",
    "new_game",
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

/// The crews' sprites. Those that face a way are listed as the arms of a tray
/// are: toward +x on screen, then +y, -x and -y.
pub struct CrewSprites {
    /// By trade: builders, power, data, delivery.
    pub trucks: [[Placed; 4]; 4],
    /// By trade, then two poses walking and two working.
    pub workers: [[Placed; 4]; 4],
    /// With the arm raised, then digging.
    pub excavators: [[Placed; 2]; 4],
    pub cone: Placed,
    pub stake: Placed,
    pub spoil: Placed,
    pub pallet: Placed,
    pub parcels: Placed,
    pub dust: [Placed; 3],
    /// An open trench, in pieces like a tray.
    pub dug: TrayLook,
}

pub struct Sprites {
    pub crew: CrewSprites,
    pub grass: [Placed; 3],
    pub asphalt: Placed,
    pub pull_over: Placed,
    lane_lines: [Placed; 2],
    pub highlight: Placed,
    pub trench: Placed,
    /// The line around the company's land, running along x and along y.
    boundaries: [Placed; 2],
    /// Utility entry cabinets: power then internet, each along x and y.
    entries: [[Placed; 2]; 2],
    /// By the ID of the flooring, wall or tray.
    floors: BTreeMap<Id, Placed>,
    walls: BTreeMap<Id, [Placed; 4]>,
    trays: BTreeMap<Id, TrayLook>,
    /// Stands in for content that is not in the registry.
    unknown: Placed,
    pub trees: [Placed; 2],
    pub lamp_post: Placed,
    pub lamp_light: Placed,
    pub lamp_glow: Placed,
}

fn along(axis: Axis) -> usize {
    usize::from(axis == Axis::Y)
}

impl Sprites {
    pub fn floor(&self, kind: &Id) -> Placed {
        self.floors.get(kind).copied().unwrap_or(self.unknown)
    }

    pub fn wall(&self, kind: &Id, axis: Axis, low: bool) -> Placed {
        let index = along(axis) + 2 * usize::from(low);
        self.walls.get(kind).map_or(self.unknown, |w| w[index])
    }

    /// Any wall, for showing where one would go.
    pub fn preview_wall(&self) -> Option<&Id> {
        self.walls.keys().next()
    }

    pub fn tray(&self, kind: &Id) -> TrayLook {
        self.trays.get(kind).copied().unwrap_or(TrayLook {
            hub: self.unknown,
            arms: [self.unknown; 4],
        })
    }

    pub fn entry(&self, service: Service, axis: Axis) -> Placed {
        self.entries[usize::from(service == Service::Internet)][along(axis)]
    }

    pub fn lane_line(&self, axis: Axis) -> Placed {
        self.lane_lines[along(axis)]
    }

    pub fn boundary(&self, axis: Axis) -> Placed {
        self.boundaries[along(axis)]
    }
}

/// A magenta square, for art that is not there.
fn marker() -> (Image, [i32; 2]) {
    let mut image = Image::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            image.put(x, y, [255, 0, 255, 255]);
        }
    }
    (image, [4, 0])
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
    fn marker(&mut self) -> usize {
        let (image, anchor) = marker();
        self.images.push(image);
        self.anchors.push(anchor);
        self.images.len() - 1
    }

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
            marker()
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
    let [asphalt, highlight, trench] = ["asphalt", "highlight", "trench"].map(&mut get);
    let pull_over = get("pull_over");
    let lane_lines = ["lane_line_x", "lane_line_y"].map(&mut get);
    let boundaries = ["boundary_x", "boundary_y"].map(&mut get);
    let entries = ["power", "internet"]
        .map(|service| ["x", "y"].map(|axis| get(&format!("entry_{service}_{axis}"))));
    let trades = ["builders", "power", "data", "delivery"];
    let trucks = trades.map(|t| [0, 1, 2, 3].map(|d| get(&format!("truck_{t}_{d}"))));
    let workers = trades
        .map(|t| ["walk_0", "walk_1", "work_0", "work_1"].map(|p| get(&format!("worker_{t}_{p}"))));
    let excavators = [0, 1, 2, 3].map(|d| [0, 1].map(|p| get(&format!("excavator_{d}_{p}"))));
    let [cone, stake, spoil, pallet, parcels] =
        ["cone", "stake", "spoil", "pallet", "parcels"].map(&mut get);
    let dust = [0, 1, 2].map(|f| get(&format!("dust_{f}")));
    let dug_hub = get("dug_hub");
    let dug_arms = [0, 1, 2, 3].map(|a| get(&format!("dug_arm_{a}")));
    let trees = [get("tree_broadleaf"), get("tree_conifer")];
    let [lamp_post, lamp_light, lamp_glow] = ["lamp_post", "lamp_light", "lamp_glow"].map(&mut get);
    // A name that no sprite has, which yields the marker without a warning.
    let unknown = loader.marker();

    // Whatever flooring, walls and trays the mods define.
    let floors: Vec<(Id, usize)> = registry
        .flooring
        .iter()
        .map(|(id, f)| (id.clone(), loader.get_id(f.spec.sprite.as_str())))
        .collect();
    let walls: Vec<(Id, [usize; 4])> = registry
        .wall
        .iter()
        .map(|(id, w)| {
            let sprites = WALL_SPRITES.map(|end| loader.get_id(&format!("{}{end}", w.spec.sprite)));
            (id.clone(), sprites)
        })
        .collect();
    let trays: Vec<(Id, [usize; 5])> = registry
        .tray
        .iter()
        .map(|(id, t)| {
            let sprites = TRAY_SPRITES.map(|end| loader.get_id(&format!("{}{end}", t.spec.sprite)));
            (id.clone(), sprites)
        })
        .collect();

    let icons: [usize; 17] = ICON_NAMES.map(|name| loader.get(&format!("icon_{name}")));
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
        asphalt: placed(asphalt),
        pull_over: placed(pull_over),
        lane_lines: lane_lines.map(placed),
        highlight: placed(highlight),
        trench: placed(trench),
        crew: CrewSprites {
            trucks: trucks.map(|t| t.map(placed)),
            workers: workers.map(|t| t.map(placed)),
            excavators: excavators.map(|d| d.map(placed)),
            cone: placed(cone),
            stake: placed(stake),
            spoil: placed(spoil),
            pallet: placed(pallet),
            parcels: placed(parcels),
            dust: dust.map(placed),
            dug: TrayLook {
                hub: placed(dug_hub),
                arms: dug_arms.map(placed),
            },
        },
        boundaries: boundaries.map(placed),
        entries: entries.map(|pair| pair.map(placed)),
        floors: floors.into_iter().map(|(id, i)| (id, placed(i))).collect(),
        walls: walls
            .into_iter()
            .map(|(id, i)| (id, i.map(placed)))
            .collect(),
        trays: trays
            .into_iter()
            .map(|(id, [hub, a, b, c, d])| {
                let look = TrayLook {
                    hub: placed(hub),
                    arms: [a, b, c, d].map(placed),
                };
                (id, look)
            })
            .collect(),
        unknown: placed(unknown),
        trees: trees.map(placed),
        lamp_post: placed(lamp_post),
        lamp_light: placed(lamp_light),
        lamp_glow: placed(lamp_glow),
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
        build,
        utilities,
        servers,
        new_game,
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
            build,
            utilities,
            servers,
            new_game,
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
        assert!(art.missing.contains(&"base:sprite/asphalt".to_owned()));
    }
}
