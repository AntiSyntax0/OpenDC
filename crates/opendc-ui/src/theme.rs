//! Colors of the classic look: warm grey panels with chunky bevels.

use opendc_render::Rgba;

const fn rgb(hex: u32) -> Rgba {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

pub const FACE: Rgba = rgb(0xaca490);
pub const FACE_PRESSED: Rgba = rgb(0x948c78);
pub const FACE_HOVER: Rgba = rgb(0xbcb49c);
pub const LIGHT: Rgba = rgb(0xdcd4bc);
pub const DARK: Rgba = rgb(0x645c4c);
pub const OUTLINE: Rgba = rgb(0x24201a);
/// Background of lists and text areas.
pub const WELL: Rgba = rgb(0xc4bca4);
pub const ROW_HOVER: Rgba = rgb(0xd4ccb4);
pub const SELECTED: Rgba = rgb(0x34508c);
pub const TEXT: Rgba = rgb(0x14120e);
pub const TEXT_SOFT: Rgba = rgb(0x4c463a);
pub const TEXT_LIGHT: Rgba = rgb(0xffffff);
pub const TEXT_SHADOW: Rgba = [0, 0, 0, 150];
pub const HEADING: Rgba = rgb(0x6c2c10);
pub const WARNING: Rgba = rgb(0x9c1c10);
pub const MONEY: Rgba = rgb(0x0c4c14);
pub const TOOLTIP: Rgba = rgb(0xfcf4b4);
/// Words that lead to the glossary.
pub const LINK: Rgba = rgb(0x1c40a8);

pub const TITLE_BROWN: Rgba = rgb(0x9c5c30);
pub const TITLE_BLUE: Rgba = rgb(0x43648c);
pub const TITLE_GREEN: Rgba = rgb(0x4a7440);
