//! Turns the sprites of the loaded mods into a texture atlas.

use std::collections::BTreeMap;

use anyhow::Result;
use opendc_data::defs::{CoolingRole, Service, TrayCarries, UnitRole};
use opendc_data::geom::Axis;
use opendc_data::{Id, RACK_SPRITES, Registry, SHELF_SPRITES, TRAY_SPRITES, WALL_SPRITES};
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
    pub music: SpriteId,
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
    pub racks: SpriteId,
    pub business: SpriteId,
    pub monitor: SpriteId,
    pub saves: SpriteId,
    pub help: SpriteId,
    pub inventory: SpriteId,
    pub problems: SpriteId,
    pub planning: SpriteId,
    pub blueprints: SpriteId,
    pub cooling: SpriteId,
    pub notes: SpriteId,
    pub globe: SpriteId,
    pub company: SpriteId,
    pub power: SpriteId,
    pub staff: SpriteId,
    pub finance: SpriteId,
    pub research: SpriteId,
    pub messages: SpriteId,
    pub glossary: SpriteId,
    pub drives: SpriteId,
}

/// The letters of the fallback font, made by `tools/dev/make_fallback_font.py`
/// from Ark Pixel Font (SIL Open Font License 1.1).
const FALLBACK_FONT: &[u8] = include_bytes!("../assets/fallback_font.bin");

/// The fallback font's characters as white pictures, each with how far above
/// or below the line's top it starts and how wide it is.
fn fallback_glyphs() -> Vec<(char, i32, i32, Image)> {
    let mut out = Vec::new();
    let mut rest = FALLBACK_FONT;
    while rest.len() >= 9 {
        let code = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let (dy, width) = (i32::from(rest[4] as i8), i32::from(rest[5]));
        let (cols, rows) = (u32::from(rest[6]), u32::from(rest[7]));
        let size = 8 + rows as usize * 2;
        if rest.len() < size {
            break;
        }
        let mut image = Image::new(cols.max(1), rows.max(1));
        for y in 0..rows {
            let at = 8 + y as usize * 2;
            let bits = u16::from_be_bytes([rest[at], rest[at + 1]]);
            for x in 0..cols {
                if bits & (0x8000 >> x) != 0 {
                    image.put(x, y, [255; 4]);
                }
            }
        }
        if let Some(c) = char::from_u32(code) {
            out.push((c, dy, width, image));
        }
        rest = &rest[size..];
    }
    out
}

const ICON_NAMES: [&str; 38] = [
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
    "racks",
    "business",
    "monitor",
    "saves",
    "help",
    "inventory",
    "problems",
    "music",
    "planning",
    "blueprints",
    "cooling",
    "notes",
    "globe",
    "company",
    "power",
    "staff",
    "finance",
    "research",
    "messages",
    "glossary",
    "drives",
];

/// The roles of the power chain, in the order they are numbered.
const UNIT_ROLES: [UnitRole; 6] = [
    UnitRole::Transformer,
    UnitRole::TransferSwitch,
    UnitRole::Ups,
    UnitRole::BatteryCabinet,
    UnitRole::Generator,
    UnitRole::FuelTank,
];

const HUNG_COOLERS: [CoolingRole; 4] = [
    CoolingRole::ExhaustFan,
    CoolingRole::WallUnit,
    CoolingRole::IndoorUnit,
    CoolingRole::Evaporative,
];

/// What stands, whether on a roof, and the name of its pictures.
const STANDING_COOLERS: [(CoolingRole, bool, &str); 19] = [
    (CoolingRole::Crac, false, "crac"),
    (CoolingRole::Condenser, false, "condenser"),
    (CoolingRole::Condenser, true, "roof_condenser"),
    (CoolingRole::Rooftop, true, "rooftop"),
    (CoolingRole::Chiller, false, "chiller"),
    (CoolingRole::Chiller, true, "roof_chiller"),
    (CoolingRole::WaterChiller, false, "water_chiller"),
    (CoolingRole::Tower, false, "tower"),
    (CoolingRole::Tower, true, "roof_tower"),
    (CoolingRole::DryCooler, false, "dry_cooler"),
    (CoolingRole::DryCooler, true, "roof_dry_cooler"),
    (CoolingRole::Pump, false, "pump"),
    (CoolingRole::Crah, false, "crah"),
    (CoolingRole::WaterTank, false, "water_tank"),
    (CoolingRole::InRow, false, "in_row"),
    (CoolingRole::InRowWater, false, "in_row_water"),
    (CoolingRole::Cdu, false, "cdu"),
    (CoolingRole::Humidifier, false, "humidifier"),
    (CoolingRole::Dehumidifier, false, "dehumidifier"),
];

/// The names of the pictures of equipment in a rack, without the side.
const UNIT_SPRITES: [&str; 34] = [
    "front_lff_1u",
    "front_lff_2u",
    "front_lff_4u",
    "front_sff_1u",
    "front_sff_2u",
    "front_sff_4u",
    "front_nvme_1u",
    "front_nvme_2u",
    "front_nvme_4u",
    "front_gpu_1u",
    "front_gpu_2u",
    "front_gpu_4u",
    "front_switch_1u",
    "front_patch_1u",
    "front_blank_1u",
    "rear_server_1u",
    "rear_server_2u",
    "rear_server_4u",
    "rear_switch_1u",
    "rear_patch_1u",
    "front_tower_2u",
    "front_tower_3u",
    "front_tower_4u",
    "front_tower_5u",
    "front_tower_6u",
    "front_tower_7u",
    "front_tower_8u",
    "rear_tower_2u",
    "rear_tower_3u",
    "rear_tower_4u",
    "rear_tower_5u",
    "rear_tower_6u",
    "rear_tower_7u",
    "rear_tower_8u",
];

/// The name the fixtures give the front of a switch model of some height, so
/// that a model with a picture of its own is drawn with it.
pub fn net_front(model: &Id, height: u8) -> String {
    format!("net:{model}_{height}u")
}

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
    /// By trade: builders, power, data, delivery, technician.
    pub trucks: [[Placed; 4]; 5],
    /// By trade, then two poses walking and two working.
    pub workers: [[Placed; 4]; 5],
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
    pub tile_fill: Placed,
    /// Pointing toward +x on screen, then +y, -x and -y.
    pub front_arrows: [Placed; 4],
    pub trench: Placed,
    /// The line around the company's land, running along x and along y.
    boundaries: [Placed; 2],
    /// Utility entry cabinets: power, internet and water, each along x and y.
    entries: [[Placed; 2]; 3],
    /// By the ID of the flooring, wall or tray.
    floors: BTreeMap<Id, Placed>,
    walls: BTreeMap<Id, [Placed; 4]>,
    trays: BTreeMap<Id, TrayLook>,
    /// By the ID of the rack or shelving.
    racks: BTreeMap<Id, [Placed; 4]>,
    shelves: BTreeMap<Id, [Placed; 2]>,
    panels: [Placed; 2],
    /// The floor and yard units, by role and by the way each faces.
    plant: Vec<[Placed; 4]>,
    /// Fans and units hung on walls: [`HUNG_COOLERS`], each along x and y.
    hung: [[Placed; 2]; 4],
    /// [`STANDING_COOLERS`], by the way each faces.
    coolers: [[Placed; 4]; 19],
    /// By name, as seen on the left and right faces.
    units: BTreeMap<&'static str, [Placed; 2]>,
    /// The fronts of switch models that have their own, by the name the
    /// fixtures give them: [`net_front`].
    net_fronts: BTreeMap<String, [Placed; 2]>,
    /// A single white pixel, for status lights.
    pub led: Placed,
    /// White, to be tinted: data, power then pipes, each overhead then
    /// underfloor.
    bundles: [[TrayLook; 2]; 3],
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

    /// A rack whose front points in a direction of the view: down right,
    /// down left, up left or up right.
    pub fn rack(&self, kind: &Id, facing: usize) -> Placed {
        self.racks.get(kind).map_or(self.unknown, |r| r[facing % 4])
    }

    pub fn shelving(&self, kind: &Id, along_y: bool) -> Placed {
        self.shelves
            .get(kind)
            .map_or(self.unknown, |s| s[usize::from(along_y)])
    }

    pub fn plant(&self, role: UnitRole, facing: usize) -> Placed {
        self.plant
            .get(role as usize)
            .map_or(self.unknown, |r| r[facing % 4])
    }

    /// A fan or unit that hangs on a wall.
    pub fn hung(&self, role: CoolingRole, axis: Axis) -> Placed {
        HUNG_COOLERS
            .iter()
            .position(|&r| r == role)
            .map_or(self.unknown, |i| self.hung[i][along(axis)])
    }

    /// A fan or unit that stands on a floor, in the yard or on a roof.
    pub fn cooler(&self, role: CoolingRole, roof: bool, facing: usize) -> Placed {
        STANDING_COOLERS
            .iter()
            .position(|&(r, on_roof, _)| r == role && on_roof == roof)
            .map_or(self.unknown, |i| self.coolers[i][facing % 4])
    }

    pub fn panel(&self, axis: Axis) -> Placed {
        self.panels[along(axis)]
    }

    /// Equipment on the left or right face of a rack. A switch model with
    /// no front of its own shows the shared one.
    pub fn unit(&self, name: &str, right: bool) -> Placed {
        if let Some(pair) = self.net_fronts.get(name) {
            return pair[usize::from(right)];
        }
        let name = if name.starts_with("net:") {
            "front_switch_1u"
        } else {
            name
        };
        self.units
            .get(name)
            .map_or(self.unknown, |u| u[usize::from(right)])
    }

    pub fn bundle(&self, carries: TrayCarries, overhead: bool) -> TrayLook {
        let kind = match carries {
            TrayCarries::Data => 0,
            TrayCarries::Power => 1,
            // Nothing lies in a duct.
            TrayCarries::Pipe | TrayCarries::ColdDuct | TrayCarries::HotDuct => 2,
        };
        self.bundles[kind][usize::from(!overhead)]
    }

    pub fn entry(&self, service: Service, axis: Axis) -> Placed {
        let of = match service {
            Service::Power => 0,
            Service::Internet => 1,
            Service::Water => 2,
        };
        self.entries[of][along(axis)]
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
    let tile_fill = get("tile_fill");
    let front_arrows = [0, 1, 2, 3].map(|d| get(&format!("front_arrow_{d}")));
    let lane_lines = ["lane_line_x", "lane_line_y"].map(&mut get);
    let boundaries = ["boundary_x", "boundary_y"].map(&mut get);
    let entries = ["power", "internet", "water"]
        .map(|service| ["x", "y"].map(|axis| get(&format!("entry_{service}_{axis}"))));
    let trades = ["builders", "power", "data", "delivery", "tech"];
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
    let panels = ["panel_x", "panel_y"].map(&mut get);
    let plant: Vec<[usize; 4]> = UNIT_ROLES
        .iter()
        .map(|role| [0, 1, 2, 3].map(|way| get(&format!("plant_{}_{way}", role.name()))))
        .collect();
    let hung = HUNG_COOLERS
        .map(|role| ["x", "y"].map(|axis| get(&format!("cool_{}_{axis}", role.name()))));
    let coolers = STANDING_COOLERS
        .map(|(_, _, name)| [0, 1, 2, 3].map(|way| get(&format!("cool_{name}_{way}"))));
    let units = UNIT_SPRITES.map(|name| ["l", "r"].map(|side| get(&format!("unit_{name}_{side}"))));
    let led = get("led");
    let bundles = ["data", "power", "pipe"].map(|carries| {
        ["overhead", "underfloor"].map(|mount| {
            // Pipes only hang overhead.
            let mount = if carries == "pipe" { "overhead" } else { mount };
            let start = format!("bundle_{carries}_{mount}");
            ["hub", "arm_0", "arm_1", "arm_2", "arm_3"].map(|part| get(&format!("{start}_{part}")))
        })
    });
    // A name that no sprite has, which yields the marker without a warning.
    let unknown = loader.marker();

    // A switch model's own front, by its mod's sprite of the model's name.
    let mut net_fronts: Vec<(String, [usize; 2])> = Vec::new();
    for id in loader.registry.switch.keys() {
        for height in [1, 2, 4] {
            let stem = format!(
                "{}:sprite/unit_front_net_{}_{height}u",
                id.namespace(),
                id.name()
            );
            let has = |side: &str| {
                format!("{stem}_{side}")
                    .parse::<Id>()
                    .is_ok_and(|s| loader.registry.sprite.contains_key(&s))
            };
            if has("l") && has("r") {
                let pair = ["l", "r"].map(|side| loader.get_id(&format!("{stem}_{side}")));
                net_fronts.push((net_front(id, height), pair));
            }
        }
    }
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

    let racks: Vec<(Id, [usize; 4])> = registry
        .rack
        .iter()
        .map(|(id, r)| {
            let sprite = &r.spec.item.sprite;
            let ids = RACK_SPRITES.map(|end| loader.get_id(&format!("{sprite}{end}")));
            (id.clone(), ids)
        })
        .collect();
    let shelves: Vec<(Id, [usize; 2])> = registry
        .shelving
        .iter()
        .map(|(id, s)| {
            let sprite = &s.spec.sprite;
            let ids = SHELF_SPRITES.map(|end| loader.get_id(&format!("{sprite}{end}")));
            (id.clone(), ids)
        })
        .collect();

    let icons: [usize; 38] = ICON_NAMES.map(|name| loader.get(&format!("icon_{name}")));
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
    // What the game's own font does not draw comes from the fallback font,
    // unless a mod provides it.
    let mut extra: BTreeMap<char, (i32, i32, usize)> = BTreeMap::new();
    for (c, dy, width, image) in fallback_glyphs() {
        if !glyph_ids.contains_key(&c) {
            loader.images.push(image);
            loader.anchors.push([0, 0]);
            extra.insert(c, (dy, width, loader.images.len() - 1));
        }
    }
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
        plant: plant.into_iter().map(|i| i.map(placed)).collect(),
        grass: grass.map(placed),
        asphalt: placed(asphalt),
        pull_over: placed(pull_over),
        lane_lines: lane_lines.map(placed),
        highlight: placed(highlight),
        tile_fill: placed(tile_fill),
        front_arrows: front_arrows.map(placed),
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
        racks: racks
            .into_iter()
            .map(|(id, i)| (id, i.map(placed)))
            .collect(),
        shelves: shelves
            .into_iter()
            .map(|(id, i)| (id, i.map(placed)))
            .collect(),
        panels: panels.map(placed),
        hung: hung.map(|pair| pair.map(placed)),
        coolers: coolers.map(|four| four.map(placed)),
        units: UNIT_SPRITES
            .into_iter()
            .zip(units)
            .map(|(name, pair)| (name, pair.map(placed)))
            .collect(),
        net_fronts: net_fronts
            .into_iter()
            .map(|(name, pair)| (name, pair.map(placed)))
            .collect(),
        led: placed(led),
        bundles: bundles.map(|mounts| {
            mounts.map(|[hub, a, b, c, d]| TrayLook {
                hub: placed(hub),
                arms: [a, b, c, d].map(placed),
            })
        }),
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
        racks,
        business,
        monitor,
        saves,
        help,
        inventory,
        problems,
        music,
        planning,
        blueprints,
        cooling,
        notes,
        globe,
        company,
        power,
        staff,
        finance,
        research,
        messages,
        glossary,
        drives,
    ] = rest;
    let mut glyphs: BTreeMap<char, Glyph> = glyphs
        .into_iter()
        .map(|(c, i)| {
            let glyph = Glyph {
                sprite: ids[i],
                width: loader.images[i].width() as i32,
                dy: 0,
            };
            (c, glyph)
        })
        .collect();
    for (c, (dy, width, i)) in extra {
        glyphs.insert(
            c,
            Glyph {
                sprite: ids[i],
                width,
                dy,
            },
        );
    }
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
            racks,
            business,
            monitor,
            saves,
            help,
            inventory,
            problems,
            music,
            planning,
            blueprints,
            cooling,
            notes,
            globe,
            company,
            power,
            staff,
            finance,
            research,
            messages,
            glossary,
            drives,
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
        assert_eq!(font.glyph('\u{1f600}').sprite, font.glyph('?').sprite);
    }

    #[test]
    fn every_language_can_be_drawn() {
        let registry = mods::load_bundled().unwrap().0.registry;
        let font = build(&registry).unwrap().interface.skin.font;
        let unknown = font.glyph('\u{1f600}').sprite;
        for (code, table) in &registry.lang {
            for text in table.values() {
                for c in text
                    .chars()
                    .filter(|c| *c > '~' && !c.is_control() && *c != '\u{ad}')
                {
                    assert_ne!(font.glyph(c).sprite, unknown, "{code}: {c:?}");
                }
            }
        }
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
