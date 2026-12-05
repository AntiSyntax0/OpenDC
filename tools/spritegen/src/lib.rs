//! Draws every sprite of the base game. The results are committed under
//! `mods/base`, so players and modders see ordinary PNG files.

mod cooling;
mod crew;
mod decor;
mod equipment;
mod font;
mod furniture;
mod icons;
pub mod installer;
mod lab;
mod office;
mod paint;
mod plant;
mod props;
mod site;
mod terrain;
mod walls;

use std::fmt::Write;

use opendc_data::defs::CoolingRole;
use opendc_render::Image;
use opendc_render::iso::Axis;
use opendc_render::rack::Side;

use crate::paint::Drawing;

const SHEET_WIDTH: u32 = 512;

pub struct Sheet {
    /// Also the ID of its image entry.
    pub name: &'static str,
    pub image: Image,
}

pub struct Output {
    pub sheets: Vec<Sheet>,
    /// The data file that describes the sheets.
    pub data: String,
}

fn terrain_drawings() -> Vec<(String, Drawing)> {
    let mut list: Vec<(String, Drawing)> = (0..3)
        .map(|v| (format!("grass_{v}"), terrain::grass(v)))
        .collect();
    list.push(("concrete".into(), terrain::concrete()));
    list.push(("asphalt".into(), terrain::asphalt()));
    list.push(("pull_over".into(), terrain::pull_over()));
    list.push(("floor".into(), terrain::floor()));
    list.push(("floor_perforated".into(), terrain::perforated()));
    list.push(("highlight".into(), terrain::highlight()));
    list.push(("tile_fill".into(), terrain::fill()));
    for direction in 0..4 {
        list.push((
            format!("front_arrow_{direction}"),
            terrain::front_arrow(direction),
        ));
    }
    list
}

fn wall_drawings() -> Vec<(String, Drawing)> {
    let mut list = Vec::new();
    for (axis, axis_name) in [(Axis::X, "x"), (Axis::Y, "y")] {
        for (height, height_name) in [(walls::FULL_HEIGHT, "full"), (walls::LOW_HEIGHT, "low")] {
            for (door, door_name) in [(false, "wall"), (true, "door")] {
                list.push((
                    format!("{door_name}_{axis_name}_{height_name}"),
                    walls::wall(axis, height, door),
                ));
                let mesh = if door { "mesh_door" } else { "mesh" };
                list.push((
                    format!("{mesh}_{axis_name}_{height_name}"),
                    walls::mesh(axis, height, door),
                ));
                if !door {
                    list.push((
                        format!("vent_wall_{axis_name}_{height_name}"),
                        walls::grille(axis, height),
                    ));
                }
                // A curtain is walked through, and panels are not.
                let closed = if door { "curtain" } else { "aisle_panel" };
                list.push((
                    format!("{closed}_{axis_name}_{height_name}"),
                    walls::containment(axis, height, door),
                ));
            }
        }
    }
    list
}

fn prop_drawings() -> Vec<(String, Drawing)> {
    vec![
        ("tree_broadleaf".into(), props::broadleaf()),
        ("tree_conifer".into(), props::conifer()),
        ("lamp_post".into(), props::lamp_post()),
        ("lamp_light".into(), props::lamp_light()),
        ("lamp_glow".into(), props::lamp_glow()),
    ]
}

fn equipment_drawings() -> Vec<(String, Drawing)> {
    let mut list = Vec::new();
    for (name, units, open) in [
        ("rack", 42, false),
        ("rack_cabinet_24", 24, false),
        ("rack_open_42", 42, true),
        ("rack_open_12", 12, true),
    ] {
        for facing in 0..4 {
            list.push((
                format!("{name}_{facing}"),
                equipment::cabinet(facing, units, open),
            ));
        }
    }
    for (axis, axis_name) in [(Axis::X, "x"), (Axis::Y, "y")] {
        list.push((format!("panel_{axis_name}"), equipment::panel(axis)));
        list.push((format!("shelving_{axis_name}"), equipment::shelving(axis)));
        list.push((format!("lab_desk_{axis_name}"), furniture::lab_desk(axis)));
        list.push((format!("lab_bench_{axis_name}"), lab::bench(axis)));
        list.push((
            format!("lobby_desk_{axis_name}"),
            furniture::lobby_desk(axis),
        ));
        list.push((format!("plant_pot_{axis_name}"), office::plant_pot(axis)));
        list.push((
            format!("lounge_sofa_{axis_name}"),
            office::lounge_sofa(axis),
        ));
        for (name, draw) in [
            ("office_desk", furniture::office_desk as fn(Axis) -> _),
            ("table", furniture::table),
            ("vending_machine", decor::vending_machine),
            ("coffee_machine", decor::coffee_machine),
            ("water_cooler", decor::water_cooler),
            ("locker", decor::locker),
            ("toilet", furniture::toilet),
            ("sink", furniture::sink),
            ("rug", decor::rug),
            ("tv", decor::tv),
            ("poster", furniture::poster),
        ] {
            list.push((format!("{name}_{axis_name}"), draw(axis)));
        }
    }
    for unit in equipment::UNITS {
        for &height in unit.heights() {
            for (side, side_name) in [(Side::Left, "l"), (Side::Right, "r")] {
                list.push((
                    format!("unit_{}_{height}u_{side_name}", unit.name()),
                    equipment::unit(unit, height, side),
                ));
            }
        }
    }
    for front in &equipment::NET_FRONTS {
        for (side, side_name) in [(Side::Left, "l"), (Side::Right, "r")] {
            list.push((
                format!(
                    "unit_front_net_{}_{}u_{side_name}",
                    front.model,
                    front.height()
                ),
                equipment::net_front(front, side),
            ));
        }
    }
    for (role, name) in plant::ROLES {
        for facing in 0..4 {
            list.push((format!("plant_{name}_{facing}"), plant::unit(role, facing)));
        }
    }
    for role in [
        CoolingRole::ExhaustFan,
        CoolingRole::WallUnit,
        CoolingRole::IndoorUnit,
        CoolingRole::Evaporative,
    ] {
        for (axis, axis_name) in [(Axis::X, "x"), (Axis::Y, "y")] {
            let name = format!("cool_{}_{axis_name}", role.name());
            list.push((name, cooling::hung(role, axis)));
        }
    }
    for (role, roof, name) in [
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
    ] {
        for facing in 0..4 {
            let drawing = cooling::standing(role, facing, roof);
            list.push((format!("cool_{name}_{facing}"), drawing));
        }
    }
    list.push(("led".into(), equipment::led()));
    list
}

fn site_drawings() -> Vec<(String, Drawing)> {
    use site::Cable;
    let mut list = Vec::new();
    list.push((
        "tray_pipe_overhead_hub".into(),
        site::tray(Cable::Pipe, true, None),
    ));
    list.push((
        "bundle_pipe_overhead_hub".into(),
        site::bundle(Cable::Pipe, true, None),
    ));
    for arm in 0..4 {
        list.push((
            format!("tray_pipe_overhead_arm_{arm}"),
            site::tray(Cable::Pipe, true, Some(arm)),
        ));
        list.push((
            format!("bundle_pipe_overhead_arm_{arm}"),
            site::bundle(Cable::Pipe, true, Some(arm)),
        ));
    }
    for (hot, duct, vent) in [
        (false, "cold_duct", "supply_vent"),
        (true, "hot_duct", "return_vent"),
    ] {
        for (name, grille) in [(duct, false), (vent, true)] {
            list.push((format!("tray_{name}_hub"), site::duct(hot, grille, None)));
            for arm in 0..4 {
                list.push((
                    format!("tray_{name}_arm_{arm}"),
                    site::duct(hot, false, Some(arm)),
                ));
            }
        }
    }
    for (cable, cable_name) in [(Cable::Power, "power"), (Cable::Data, "data")] {
        for (overhead, mount) in [(true, "overhead"), (false, "underfloor")] {
            let prefix = format!("tray_{cable_name}_{mount}");
            list.push((format!("{prefix}_hub"), site::tray(cable, overhead, None)));
            for arm in 0..4 {
                list.push((
                    format!("{prefix}_arm_{arm}"),
                    site::tray(cable, overhead, Some(arm)),
                ));
            }
            let prefix = format!("bundle_{cable_name}_{mount}");
            list.push((format!("{prefix}_hub"), site::bundle(cable, overhead, None)));
            for arm in 0..4 {
                list.push((
                    format!("{prefix}_arm_{arm}"),
                    site::bundle(cable, overhead, Some(arm)),
                ));
            }
        }
    }
    for (axis, axis_name) in [(Axis::X, "x"), (Axis::Y, "y")] {
        for (cable, service) in [
            (Cable::Power, "power"),
            (Cable::Data, "internet"),
            (Cable::Pipe, "water"),
        ] {
            list.push((
                format!("entry_{service}_{axis_name}"),
                site::entry(cable, axis),
            ));
        }
        list.push((format!("boundary_{axis_name}"), site::boundary(axis)));
        list.push((format!("lane_line_{axis_name}"), site::lane_line(axis)));
    }
    list.push(("trench".into(), site::trench()));
    list
}

fn crew_drawings() -> Vec<(String, Drawing)> {
    let mut list = Vec::new();
    for (trade, trade_name) in crew::TRADES {
        for direction in 0..4 {
            list.push((
                format!("truck_{trade_name}_{direction}"),
                crew::truck(trade, direction),
            ));
        }
        for (pose, pose_name) in crew::WORKER_POSES.iter().enumerate() {
            list.push((
                format!("worker_{trade_name}_{pose_name}"),
                crew::worker(trade, pose),
            ));
        }
    }
    for direction in 0..4 {
        for (digging, pose) in [(false, 0), (true, 1)] {
            list.push((
                format!("excavator_{direction}_{pose}"),
                crew::excavator(direction, digging),
            ));
        }
    }
    list.push(("cone".into(), crew::cone()));
    list.push(("stake".into(), crew::stake()));
    list.push(("spoil".into(), crew::spoil()));
    list.push(("pallet".into(), crew::pallet()));
    list.push(("parcels".into(), crew::parcels()));
    for frame in 0..3 {
        list.push((format!("dust_{frame}"), crew::dust(frame)));
    }
    list.push(("dug_hub".into(), crew::dug(None)));
    for arm in 0..4 {
        list.push((format!("dug_arm_{arm}"), crew::dug(Some(arm))));
    }
    list
}

/// Packs drawings left to right in rows, with a pixel between them, and writes
/// their entries.
fn sheet(name: &'static str, drawings: Vec<(String, Drawing)>, data: &mut String) -> Sheet {
    sheet_of("base", name, drawings, data)
}

fn sheet_of(
    owner: &str,
    name: &'static str,
    drawings: Vec<(String, Drawing)>,
    data: &mut String,
) -> Sheet {
    let mut places = Vec::new();
    let (mut x, mut y, mut row) = (0, 0, 0);
    for (_, drawing) in &drawings {
        let (w, h) = (drawing.image.width(), drawing.image.height());
        if x + w > SHEET_WIDTH {
            (x, y, row) = (0, y + row + 1, 0);
        }
        places.push((x, y));
        x += w + 1;
        row = row.max(h);
    }
    let mut image = Image::new(SHEET_WIDTH, y + row);
    let _ = write!(
        data,
        "\n[[image]]\nid = \"{name}\"\nfile = \"sprites/{name}.png\"\n"
    );
    for ((id, drawing), (x, y)) in drawings.into_iter().zip(places) {
        image.blit(&drawing.image, x, y);
        let _ = write!(
            data,
            "\n[[sprite]]\nid = \"{id}\"\nimage = \"{owner}:image/{name}\"\nx = {x}\ny = {y}\n\
             width = {}\nheight = {}\nanchor = [{}, {}]\n",
            drawing.image.width(),
            drawing.image.height(),
            drawing.anchor[0],
            drawing.anchor[1],
        );
    }
    Sheet { name, image }
}

/// The colors of the walls in the example mod: the face, the band along the
/// top and the coping.
const EXAMPLE_PAINTS: [(&str, [u32; 3]); 3] = [
    ("blue", [0x6c9cd8, 0x4c7cb8, 0x28487c]),
    ("green", [0x84bc74, 0x649c58, 0x34602c]),
    ("yellow", [0xe8cc60, 0xc8a840, 0x7c6020]),
];

/// The sheet of the example mod that adds painted walls.
pub fn example_walls() -> Output {
    let mut drawings = Vec::new();
    for (color, [face, band, coping]) in EXAMPLE_PAINTS {
        let paint = walls::Paint {
            face: paint::rgb(face),
            band: paint::rgb(band),
            coping: paint::rgb(coping),
        };
        for (axis, axis_name) in [(Axis::X, "x"), (Axis::Y, "y")] {
            for (height, height_name) in [(walls::FULL_HEIGHT, "full"), (walls::LOW_HEIGHT, "low")]
            {
                drawings.push((
                    format!("{color}_{axis_name}_{height_name}"),
                    walls::painted(axis, height, false, paint),
                ));
            }
        }
    }
    let mut data = String::from("# Written by `cargo run -p spritegen`.\n");
    let sheets = vec![sheet_of("painted-walls", "walls", drawings, &mut data)];
    Output { sheets, data }
}

pub fn generate() -> Output {
    let mut data = String::from(
        "# Written by `cargo run -p spritegen`; edit tools/spritegen instead.\n\
         # Other mods can repaint a sheet by replacing its image entry.\n",
    );
    let sheets = vec![
        sheet("terrain", terrain_drawings(), &mut data),
        sheet("walls", wall_drawings(), &mut data),
        sheet("props", prop_drawings(), &mut data),
        sheet("equipment", equipment_drawings(), &mut data),
        sheet("site", site_drawings(), &mut data),
        sheet("crew", crew_drawings(), &mut data),
        sheet("font", font::drawings(), &mut data),
        sheet("icons", icons::drawings(), &mut data),
    ];
    Output { sheets, data }
}
