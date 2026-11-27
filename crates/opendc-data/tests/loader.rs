use opendc_data::{LoadOutcome, ModSource, load};

const BASE_DATA: &str = r#"
[[socket]]
id = "s1"
name = "S1"

[[memory_type]]
id = "ddr"
name = "DDR"

[[cpu]]
id = "one"
name = "One"
price = 100
socket = "base:socket/s1"
cores = 4
threads = 8
base_mhz = 3000
boost_mhz = 4000
idle_w = 10
tdp_w = 65
memory_types = ["base:memory_type/ddr"]
memory_channels = 2
max_sockets = 1
pcie_lanes = 20
pcie_gen = 4
compute_score = 100
"#;

fn manifest(id: &str, extra: &str) -> String {
    format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = 1\n{extra}")
}

fn mod_with(id: &str, extra: &str, data: &str) -> ModSource {
    ModSource::from_files(
        id,
        [
            ("mod.toml", manifest(id, extra)),
            ("data/content.toml", data.to_owned()),
        ],
    )
}

fn base() -> ModSource {
    mod_with("base", "", BASE_DATA)
}

fn run(extra: Vec<ModSource>) -> LoadOutcome {
    let mut sources = vec![base()];
    sources.extend(extra);
    load(sources, None).expect("base loads")
}

fn price(outcome: &LoadOutcome) -> i64 {
    outcome.registry.cpu[&"base:cpu/one".parse().unwrap()]
        .spec
        .listing
        .price
}

fn loaded(outcome: &LoadOutcome) -> Vec<&str> {
    outcome
        .report
        .loaded
        .iter()
        .map(|m| m.id.as_str())
        .collect()
}

fn reason<'a>(outcome: &'a LoadOutcome, id: &str) -> &'a str {
    let found = outcome.report.disabled.iter().find(|d| d.id == id);
    &found
        .unwrap_or_else(|| panic!("{id} was not disabled"))
        .reason
}

fn patch(price: i64) -> String {
    format!("[[patch]]\ntarget = \"base:cpu/one\"\nset = {{ price = {price} }}\n")
}

#[test]
fn a_patch_changes_one_field() {
    let outcome = run(vec![mod_with("cheap", "", &patch(5))]);
    assert_eq!(price(&outcome), 5);
    assert!(outcome.report.disabled.is_empty());
    assert!(outcome.report.conflicts.is_empty());
}

#[test]
fn unrelated_mods_changing_one_field_conflict() {
    let outcome = run(vec![
        mod_with("a", "", &patch(5)),
        mod_with("b", "", &patch(7)),
    ]);
    assert_eq!(price(&outcome), 7);
    let conflict = &outcome.report.conflicts[0];
    assert_eq!(
        (
            conflict.field.as_str(),
            conflict.overridden.as_str(),
            conflict.winner.as_str()
        ),
        ("price", "a", "b")
    );
}

#[test]
fn declared_overrides_are_not_conflicts_and_set_the_order() {
    let after = "load_after = [\"z\"]";
    let outcome = run(vec![
        mod_with("a", after, &patch(7)),
        mod_with("z", "", &patch(5)),
    ]);
    assert_eq!(loaded(&outcome), ["base", "z", "a"]);
    assert_eq!(price(&outcome), 7);
    assert!(outcome.report.conflicts.is_empty());
}

#[test]
fn the_enabled_list_selects_and_orders_mods() {
    let sources = vec![
        base(),
        mod_with("a", "", &patch(5)),
        mod_with("b", "", &patch(7)),
        mod_with("c", "", &patch(9)),
    ];
    let enabled = ["b".to_owned(), "a".to_owned(), "ghost".to_owned()];
    let outcome = load(sources, Some(&enabled)).unwrap();
    assert_eq!(loaded(&outcome), ["base", "b", "a"]);
    assert_eq!(price(&outcome), 5);
    assert!(reason(&outcome, "ghost").contains("not installed"));
}

#[test]
fn broken_mods_are_disabled_with_their_dependents() {
    let cases = [
        ("syntax", "[[cpu", "content.toml"),
        ("kind", "[[toaster]]\nid = \"t\"", "unknown kind"),
        (
            "field",
            "[[socket]]\nid = \"s\"\nname = \"S\"\ncolor = 1",
            "color",
        ),
        ("name", "[[socket]]\nid = \"s\"", "name"),
        (
            "hijack",
            "[[socket]]\nid = \"base:socket/s1\"\nname = \"S\"",
            "valid entry name",
        ),
        (
            "twice",
            "[[socket]]\nid = \"s\"\nname = \"S\"\n[[socket]]\nid = \"s\"\nname = \"S\"",
            "twice",
        ),
        (
            "target",
            "[[patch]]\ntarget = \"base:cpu/none\"\nset = { price = 1 }",
            "does not exist",
        ),
        (
            "value",
            "[[patch]]\ntarget = \"base:cpu/one\"\nset = { cores = 0 }",
            "more than zero",
        ),
        (
            "type",
            "[[patch]]\ntarget = \"base:cpu/one\"\nset = { cores = \"many\" }",
            "invalid type",
        ),
        (
            "dangling",
            "[[remove]]\ntarget = \"base:socket/s1\"",
            "does not exist",
        ),
    ];
    for (id, data, expected) in cases {
        let dependent = mod_with("child", &format!("dependencies = {{ {id} = \"*\" }}"), "");
        let outcome = run(vec![mod_with(id, "", data), dependent]);
        assert_eq!(loaded(&outcome), ["base"], "{id}");
        assert!(
            reason(&outcome, id).contains(expected),
            "{id}: {}",
            reason(&outcome, id)
        );
        assert!(reason(&outcome, "child").contains("not active"));
        assert_eq!(price(&outcome), 100, "{id} left changes behind");
    }
}

#[test]
fn optional_changes_ignore_missing_targets() {
    let data = "[[remove]]\ntarget = \"other:cpu/x\"\noptional = true";
    assert!(
        run(vec![mod_with("a", "", data)])
            .report
            .disabled
            .is_empty()
    );
}

#[test]
fn replace_and_unset_work() {
    let data = "[[patch]]\ntarget = \"base:cpu/one\"\nset = { reputation = 4 }\n";
    let first = mod_with("a", "", data);
    let second = mod_with(
        "b",
        "dependencies = { a = \"^1\" }",
        "[[patch]]\ntarget = \"base:cpu/one\"\nunset = [\"reputation\"]\n[[replace]]\ntarget = \"base:socket/s1\"\nvalue = { name = \"New\" }",
    );
    let outcome = run(vec![first, second]);
    let id = "base:cpu/one".parse().unwrap();
    assert_eq!(outcome.registry.cpu[&id].spec.listing.reputation, 0);
    assert_eq!(
        outcome.registry.socket[&"base:socket/s1".parse().unwrap()].name,
        "New"
    );
    assert!(outcome.report.conflicts.is_empty());
}

#[test]
fn version_requirements_and_cycles_are_checked() {
    let outcome = run(vec![
        mod_with("old", "dependencies = { base = \">=2\" }", ""),
        mod_with("x", "dependencies = { y = \"*\" }", ""),
        mod_with("y", "dependencies = { x = \"*\" }", ""),
    ]);
    assert!(reason(&outcome, "old").contains("version 1.0.0"));
    assert!(reason(&outcome, "x").contains("cycle"));
    assert!(reason(&outcome, "y").contains("cycle"));
    assert_eq!(loaded(&outcome), ["base"]);
}

#[test]
fn bad_manifests_and_duplicate_ids_are_reported() {
    let future = ModSource::from_files(
        "future",
        [(
            "mod.toml",
            "id = \"future\"\nname = \"f\"\nversion = \"1.0.0\"\napi = 99",
        )],
    );
    let outcome = run(vec![future, mod_with("a", "", ""), mod_with("a", "", "")]);
    assert!(reason(&outcome, "future").contains("API 99"));
    assert!(reason(&outcome, "a").contains("already uses"));
    // The first mod with that ID still loads.
    assert_eq!(loaded(&outcome), ["base", "a"]);
}

#[test]
fn a_missing_or_broken_base_game_is_fatal() {
    assert!(load(vec![], None).is_err());
    assert!(load(vec![mod_with("base", "", "[[cpu")], None).is_err());
}

#[test]
fn language_files_merge_with_english_fallback() {
    let strings = ModSource::from_files(
        "words",
        [
            ("mod.toml", manifest("words", "")),
            ("lang/en.toml", "greeting = \"Hello\"\nbye = \"Bye\"".into()),
            ("lang/fr.toml", "greeting = \"Salut\"".into()),
        ],
    );
    let registry = run(vec![strings]).registry;
    assert_eq!(registry.text("fr", "greeting"), Some("Salut"));
    assert_eq!(registry.text("fr", "bye"), Some("Bye"));
    assert_eq!(registry.text("fr", "nothing"), None);
}

#[test]
fn fingerprints_follow_content() {
    let plain = run(vec![]).registry.fingerprint();
    assert_eq!(plain, run(vec![]).registry.fingerprint());
    assert_ne!(
        plain,
        run(vec![mod_with("a", "", &patch(5))])
            .registry
            .fingerprint()
    );
}

fn png_bytes(width: u32, height: u32, color: png::ColorType) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let channels = color.samples();
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![200; width as usize * height as usize * channels])
        .unwrap();
    writer.finish().unwrap();
    bytes
}

const SPRITE_DATA: &str = r#"
[[image]]
id = "sheet"
file = "sprites/sheet.png"

[[sprite]]
id = "dot"
image = "art:image/sheet"
x = 4
y = 0
width = 4
height = 8
anchor = [2, 0]
"#;

fn art(width: u32) -> ModSource {
    mod_with("art", "", SPRITE_DATA).with_image(
        "sprites/sheet.png",
        png_bytes(width, 8, png::ColorType::Rgba),
    )
}

#[test]
fn sprites_load_and_do_not_change_the_fingerprint() {
    let outcome = run(vec![art(8)]);
    assert!(outcome.report.disabled.is_empty(), "{:?}", outcome.report);
    assert_eq!(outcome.registry.sprite.len(), 1);
    let picture = &outcome.registry.image[&"art:image/sheet".parse().unwrap()];
    assert_eq!((picture.width(), picture.rgba().len()), (8, 8 * 8 * 4));
    assert_eq!(
        outcome.registry.fingerprint(),
        run(vec![]).registry.fingerprint()
    );
}

#[test]
fn another_mod_can_repaint_an_image() {
    let repaint = mod_with(
        "repaint",
        "dependencies = { art = \"*\" }",
        "[[replace]]\ntarget = \"art:image/sheet\"\nvalue = { file = \"sprites/new.png\" }",
    )
    .with_image(
        "sprites/new.png",
        png_bytes(16, 8, png::ColorType::Grayscale),
    );
    let outcome = run(vec![art(8), repaint]);
    assert!(outcome.report.disabled.is_empty(), "{:?}", outcome.report);
    let picture = &outcome.registry.image[&"art:image/sheet".parse().unwrap()];
    // Grayscale files are expanded to RGBA.
    assert_eq!(picture.width(), 16);
    assert_eq!(picture.rgba()[..4], [200, 200, 200, 255]);
}

#[test]
fn bad_images_and_sprites_disable_their_mod() {
    let missing = mod_with("art", "", SPRITE_DATA);
    let garbage = mod_with("art", "", SPRITE_DATA).with_image("sprites/sheet.png", vec![1, 2, 3]);
    let huge = mod_with("art", "", SPRITE_DATA).with_image(
        "sprites/sheet.png",
        png_bytes(4096, 1, png::ColorType::Rgba),
    );
    for (source, expected) in [
        (missing, "no file"),
        (garbage, "not a usable PNG"),
        (huge, "larger than"),
        (art(7), "outside its image"),
    ] {
        let outcome = run(vec![source]);
        assert!(reason(&outcome, "art").contains(expected), "{expected}");
        assert!(outcome.registry.image.is_empty());
    }
}

#[test]
fn utility_plans_and_trays_are_checked() {
    let plan = |extra: &str| {
        format!(
            "[[provider]]\nid = \"p\"\nname = \"P\"\n[[utility_plan]]\nid = \"u\"\nname = \"U\"\n\
             provider = \"net:provider/p\"\nservice = \"internet\"\ncapacity = 100\n\
             install_fee = 1\ntrench_fee = 1\nmonthly_fee = 1\ninstall_days = 5\n\
             uptime_bps = 9900\n{extra}"
        )
    };
    let good = run(vec![mod_with(
        "net",
        "",
        &plan("express_fee = 5\nexpress_days = 2"),
    )]);
    assert_eq!(loaded(&good), ["base", "net"]);

    let tray = "[[tray]]\nid = \"t\"\nname = \"T\"\nprice = 1\ncarries = \"data\"\n\
                mount = \"overhead\"\ncapacity = 1\nbuild_minutes = 1\nsprite = \"net:sprite/none\"";
    let cases = [
        (plan("express_fee = 5"), "go together"),
        (plan("express_fee = 5\nexpress_days = 5"), "must be faster"),
        (plan("kwh_price_mills = 10"), "only power plans"),
        (tray.to_owned(), "does not exist"),
    ];
    for (data, expected) in cases {
        let outcome = run(vec![mod_with("net", "", &data)]);
        assert_eq!(loaded(&outcome), ["base"], "{expected}");
        let why = reason(&outcome, "net");
        assert!(why.contains(expected), "{expected}: {why}");
    }
}
