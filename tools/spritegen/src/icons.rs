//! Toolbar icons, 12x12 pixels. `.` is transparent.

use opendc_render::{Image, Rgba};

use crate::paint::{Drawing, rgb};

const SIDE: u32 = 12;

fn color(letter: u8) -> Rgba {
    match letter {
        b'k' => rgb(0x1c1812),
        b'w' => rgb(0xfcfcf4),
        b'g' => rgb(0x2c8c2c),
        b'G' => rgb(0x64cc48),
        b'r' => rgb(0xb43020),
        b'o' => rgb(0xe08828),
        b'y' => rgb(0xf8d848),
        b'b' => rgb(0x2c5ca4),
        b'B' => rgb(0x6ca4e4),
        b's' => rgb(0x6c7480),
        b'S' => rgb(0xb4bcc8),
        b'n' => rgb(0x7c4c24),
        other => panic!("unknown icon color {}", char::from(other)),
    }
}

#[rustfmt::skip]
const ICONS: &[(&str, [&str; 12])] = &[
    ("pause", [
        "............", "..kkk..kkk..", "..kwk..kwk..", "..kwk..kwk..",
        "..kwk..kwk..", "..kwk..kwk..", "..kwk..kwk..", "..kwk..kwk..",
        "..kwk..kwk..", "..kwk..kwk..", "..kkk..kkk..", "............"]),
    ("speed_1", [
        "............", "...kk.......", "...kGk......", "...kGGk.....",
        "...kGGGk....", "...kGGGGk...", "...kGGGGk...", "...kGGGk....",
        "...kGGk.....", "...kGk......", "...kk.......", "............"]),
    ("speed_2", [
        "............", "kk....kk....", "kGk...kGk...", "kGGk..kGGk..",
        "kGGGk.kGGGk.", "kGGGGkkGGGGk", "kGGGGkkGGGGk", "kGGGk.kGGGk.",
        "kGGk..kGGk..", "kGk...kGk...", "kk....kk....", "............"]),
    ("speed_3", [
        "............", "k...k...k...", "kk..kk..kk..", "kyk.kyk.kyk.",
        "kyykkyykkyyk", "kyyykyyykyyk", "kyyykyyykyyk", "kyykkyykkyyk",
        "kyk.kyk.kyk.", "kk..kk..kk..", "k...k...k...", "............"]),
    ("catalog", [
        "............", ".kkkkkkkkkk.", ".kSSSSSSSSk.", ".kSkkkkkkGk.",
        ".kSSSSSSSSk.", ".kkkkkkkkkk.", ".kSSSSSSSSk.", ".kSkkkkkkGk.",
        ".kSSSSSSSSk.", ".kkkkkkkkkk.", ".kSkkkkkkok.", ".kkkkkkkkkk."]),
    ("mods", [
        "....kk......", "...kGGk.....", "...kGGk.....", ".kkkGGkkk...",
        ".kGGGGGGk...", ".kGGGGGGkkk.", ".kGGGGGGGGGk", ".kGGGGGGGGGk",
        ".kGGGGGGkkk.", ".kGGGGGGk...", ".kGGGGGGk...", ".kkkkkkkk..."]),
    ("settings", [
        ".....kk.....", "..kk.SS.kk..", "..kSkSSkSk..", "...SSSSSS...",
        ".kkSSkkSSkk.", "kSSSk..kSSSk", "kSSSk..kSSSk", ".kkSSkkSSkk.",
        "...SSSSSS...", "..kSkSSkSk..", "..kk.SS.kk..", ".....kk....."]),
    ("rotate_left", [
        "............", "...k........", "..kk........", ".kBkkkkk....",
        "kBBBBBBBkk..", ".kBkkkkBBBk.", "..kk....kBk.", "...k.....kBk",
        ".........kBk", "....k...kBk.", ".....kkkBk..", "......kkk..."]),
    ("rotate_right", [
        "............", "........k...", "........kk..", "....kkkkkBk.",
        "..kkBBBBBBBk", ".kBBBkkkkBk.", ".kBk....kk..", "kBk.....k...",
        "kBk.........", ".kBk...k....", "..kBkkk.....", "...kkk......"]),
    ("zoom_in", [
        "...kkkk.....", "..kBBBBk....", ".kBBwwBBk...", ".kBBwwBBk...",
        ".kwwwwwwk...", ".kwwwwwwk...", ".kBBwwBBk...", "..kBwwBk....",
        "...kkkknk...", "........nnk.", ".........nnk", "..........kk"]),
    ("zoom_out", [
        "...kkkk.....", "..kBBBBk....", ".kBBBBBBk...", ".kBBBBBBk...",
        ".kwwwwwwk...", ".kwwwwwwk...", ".kBBBBBBk...", "..kBBBBk....",
        "...kkkknk...", "........nnk.", ".........nnk", "..........kk"]),
    ("walls", [
        "............", "kkkkkkkkkkkk", "kooorkooorok", "kooorkooorok",
        "kkkkkkkkkkkk", "rkooorkooork", "rkooorkooork", "kkkkkkkkkkkk",
        "kooorkooorok", "kooorkooorok", "kkkkkkkkkkkk", "............"]),
    ("problems", [
        "............", ".....kk.....", "....kyyk....", "....kyyk....",
        "...kykkyk...", "...kykkyk...", "..kyykkyyk..", "..kyykkyyk..",
        ".kyyyyyyyyk.", ".kyyykkyyyk.", "kyyyyyyyyyyk", "kkkkkkkkkkkk"]),
    ("day_night", [
        "....kkkk....", "..kkyybbkk..", ".kyyyybbbbk.", ".kyyyybbwbk.",
        "kyyyyybbbbbk", "kyyyyybbbbbk", "kyyyyybbbwbk", "kyyyyybbbbbk",
        ".kyyyybwbbk.", ".kyyyybbbbk.", "..kkyybbkk..", "....kkkk...."]),
    ("build", [
        "............", "...kkkkk....", "..kSSSSSkk..", ".kSSSSSSSSk.",
        ".kSkkSSkkSk.", ".kk..nnk.kk.", ".....nnk....", ".....nnk....",
        ".....nnk....", ".....nnk....", ".....nnk....", ".....kkk...."]),
    ("utilities", [
        "............", "...kk..kk...", "...kS..Sk...", "...kS..Sk...",
        ".kkkkkkkkkk.", ".kyyyyyyyyk.", ".kyyyyyyyyk.", "..kyyyyyyk..",
        "...kyyyyk...", "....kkkk....", ".....bb.....", ".....bb....."]),
    ("servers", [
        "............", "kkkkkkkkkkkk", "kSSSSSSSSgSk", "kSkkkkkSSSSk",
        "kkkkkkkkkkkk", "kSSSSSSSSgSk", "kSkkkkkSSSSk", "kkkkkkkkkkkk",
        "kSSSSSSSSySk", "kSkkkkkSSSSk", "kkkkkkkkkkkk", "............"]),
    ("racks", [
        "..kkkkkkkk..", "..kssssssk..", "..kSSSSSGk..", "..kssssssk..",
        "..kSSSSSGk..", "..kssssssk..", "..kSSSSSok..", "..kssssssk..",
        "..kSSSSSGk..", "..kssssssk..", "..kkkkkkkk..", "..kk....kk.."]),
    ("inventory", [
        "............", "..kkkkkkkk..", "..knnyynnk..", "..knnyynnk..",
        "..kkkkkkkk..", "............", "kkkkk.kkkkk.", "knynk.knynk.",
        "knynk.knynk.", "knnnk.knnnk.", "kkkkkkkkkkkk", "ss........ss"]),
    ("business", [
        "...........k", "..........kk", "........k.Gk", "........kkGk",
        "........kGGk", ".....kk.kGGk", ".....kGkkGGk", "..kk.kGkkGGk",
        "..kGkkGkkGGk", "..kGkkGkkGGk", "kkkkkkkkkkkk", "kkkkkkkkkkkk"]),
    ("monitor", [
        "kkkkkkkkkkkk", "kBBBBBBBBBBk", "kBBBBBBBGBBk", "kBBBBBBGkGBk",
        "kBBGBBBGBBGk", "kBGkGBGBBBBk", "kGBBBGBBBBBk", "kBBBBBBBBBBk",
        "kkkkkkkkkkkk", "....kSSk....", "..kkkSSkkk..", "..kkkkkkkk.."]),
    ("saves", [
        "kkkkkkkkkkk.", "kbSSSSSSSbbk", "kbSkkkkSSbbk", "kbSSSSSSSbbk",
        "kbSkkkkSSbbk", "kbbbbbbbbbbk", "kbbbbbbbbbbk", "kbbwwwwwwbbk",
        "kbbwwwkkwbbk", "kbbwwwkkwbbk", "kbbwwwwwwbbk", "kkkkkkkkkkkk"]),
    ("help", [
        "...kkkkkk...", "..kyyyyyyk..", ".kyykkkkyyk.", ".kyyk..kyyk.",
        "..kk...kyyk.", "......kyyk..", ".....kyyk...", ".....kyyk...",
        "......kk....", ".....kkkk...", ".....kyyk...", ".....kkkk..."]),
    ("music", [
        "....kkkkkkk.", "....kyyyyyk.", "....kkkkkyk.", "....kyk.kyk.",
        "....kyk.kyk.", "....kyk.kyk.", ".kkkkyk.kyk.", "kyyyyykkkyk.",
        "kyyyyykyyyk.", ".kkkkkkyyyk.", "......kyyyk.", ".......kkk.."]),
    ("planning", [
        ".........kk.", "........krrk", ".......kwkrk", "......kyywk.",
        ".....kyyyk..", "....kyyyk...", "...kyyyk....", "..kyyyk.....",
        ".knyyk......", ".knnk.......", ".kkk........", ".....bbbbbb."]),
    ("blueprints", [
        "kkkkkkkkkkkk", "kbbbbbbbbbbk", "kbwwwwbwwwbk", "kbwbbwbbbbbk",
        "kbwwwwbwwwbk", "kbwbbwbbbbbk", "kbwwwwbwwwbk", "kbwbbwbbbbbk",
        "kbwwwwbwwwbk", "kbbbbbbbbbbk", "kBBBBBBBBBBk", "kkkkkkkkkkkk"]),
    ("cooling", [
        ".....BB.....", "..B..BB..B..", "...B.BB.B...", ".B..BBBB..B.",
        "..B..BB..B..", "BBBBBBBBBBBB", "BBBBBBBBBBBB", "..B..BB..B..",
        ".B..BBBB..B.", "...B.BB.B...", "..B..BB..B..", ".....BB....."]),
    ("new_game", [
        "..kk........", "..kkGGk.....", "..kkGGGGGk..", "..kkGGGGGGGk",
        "..kkGGGGGk..", "..kkGGk.....", "..kk........", "..kk........",
        "..kk........", "..kk........", ".kkkk.......", "kkkkkk......"]),
    ("notes", [
        ".kkkkkkkkk..", ".kyyyyyyyk..", ".kkkkkkkkkk.", ".kyyyyyyyyk.",
        ".kybbbbbyyk.", ".kyyyyyyyyk.", ".kybbbbbbyk.", ".kyyyyyyyyk.",
        ".kybbbyyyyk.", ".kyyyyyyyyk.", ".kkkkkkkkkk.", "............"]),
    ("globe", [
        "....kkkk....", "..kkBBBBkk..", ".kBBGGBBBBk.", ".kBGGGGBBBk.",
        "kBBGGGBBBBBk", "kBBBGGBBGGBk", "kBBBBBBBGGBk", "kBBBBBBBGBBk",
        ".kBBBBBBBBk.", ".kBBBBGGBBk.", "..kkBBBBkk..", "....kkkk...."]),
    ("company", [
        "............", "..kkkkkkkk..", "..kwwkwwkk..", "..kkkkkkkk..",
        "..kwwkwwkk..", "..kkkkkkkk..", "..kwwkwwkk..", "..kkkkkkkk..",
        "..kwwkkwwk..", "..kkkkkkkk..", ".kkkkkkkkkk.", "............"]),
    ("power", [
        "......kkkk..", ".....kyyk...", "....kyyk....", "...kyyk.....",
        "..kyyykkkk..", ".kyyyyyyyk..", "..kkkkyyk...", ".....kyk....",
        "....kyk.....", "...kyk......", "..kyk.......", "..kk........"]),
    ("staff", [
        "............", "...kk..kk...", "..kwwkkwwk..", "..kwwkkwwk..",
        "...kk..kk...", "..kkkk.kkkk.", ".kBBBBkkbbbk", ".kBBBBkkbbbk",
        ".kBBBBkkbbbk", ".kBBBBkkbbbk", ".kkkkkkkkkkk", "............"]),
    ("finance", [
        "............", "....kkkkk...", "...kyyyyyk..", "...kkkkkkk..",
        "...kyyyyyk..", ".kkkkkkkkkk.", "kyyyyyyyyyyk", "kkkkkkkkkkkk",
        "kyyyyyyyyyyk", "kkkkkkkkkkkk", "kooooooooook", "kkkkkkkkkkkk"]),
    ("research", [
        "....kkkk....", "....kSSk....", "....kSSk....", "....kSSk....",
        "...kSSSSk...", "..kSSSSSSk..", "..kGGGGGGk..", ".kGGwGGGGGk.",
        ".kGGGGGwGGk.", "kGGGGGGGGGGk", "kGGwGGGGGGGk", ".kkkkkkkkkk."]),
    ("messages", [
        "............", "kkkkkkkkkkkk", "kwwwwwwwwwwk", "kwkkkkkkkwwk",
        "kwwwwwwwwwwk", "kwkkkkkwwwwk", "kwwwwwwwwwwk", "kwkkkkkkkkwk",
        "kwwwwwwwwwwk", "kkkkkkkkkkkk", "..kwwk......", "..kkk......."]),
    ("glossary", [
        "............", ".kkkkkkkkkk.", ".knkwwwwwwk.", ".knkwwkkwwk.",
        ".knkwkwwkwk.", ".knkwkkkkwk.", ".knkwkwwkwk.", ".knkwkwwkwk.",
        ".knkwwwwwwk.", ".knkkkkkkkk.", ".knnnnnnnnk.", ".kkkkkkkkkk."]),
    ("drives", [
        "............", ".kkkkkkkkkk.", ".kSSSSSSSSk.", ".kSSkkkkSSk.",
        ".kSksSSskSk.", ".kSksSSskSk.", ".kSSkkkkSSk.", ".kSSSSSSSSk.",
        ".kSSSSSSSSk.", ".kSSSSSSGGk.", ".kkkkkkkkkk.", "............"]),
];

pub fn drawings() -> Vec<(String, Drawing)> {
    ICONS
        .iter()
        .map(|(name, rows)| {
            let mut image = Image::new(SIDE, SIDE);
            for (y, row) in rows.iter().enumerate() {
                assert_eq!(row.len(), SIDE as usize, "{name} has uneven rows");
                for (x, letter) in row.bytes().enumerate() {
                    if letter != b'.' {
                        image.put(x as u32, y as u32, color(letter));
                    }
                }
            }
            (
                format!("icon_{name}"),
                Drawing {
                    image,
                    anchor: [0, 0],
                },
            )
        })
        .collect()
}
