//! A layout for a board that comes without one: expansion slots at the rear,
//! then each processor with its memory slots above and below it.

use opendc_data::defs::{BoardLayout, DimmBank, Motherboard, board_size};
use opendc_sim::server::cpu_of_dimm;

const SOCKET: u16 = 90;
const MARGIN: u16 = 14;
const COLOR: &str = "#33503a";
/// Where the first processor starts, clear of the rear slots.
const MIDDLE: u16 = 122;
/// The usual size of a large board. Smaller contents still get this much.
const LEAST: u16 = 244;

fn mm(tenths: i32) -> u16 {
    u16::try_from((tenths + 9) / 10).unwrap_or(u16::MAX)
}

pub fn arrange(board: &Motherboard) -> BoardLayout {
    let sockets = u16::from(board.cpu_sockets.max(1));
    let counts: Vec<(u8, u8)> = (0..sockets)
        .map(|socket| {
            let own = (0..board.dimm_slots)
                .filter(|&i| u16::from(cpu_of_dimm(board, i)) == socket)
                .count() as u8;
            (own.div_ceil(2), own / 2)
        })
        .collect();
    let bank = |count: u8| mm(i32::from(count) * board_size::DIMM_PITCH);
    let tallest = counts
        .iter()
        .map(|&(a, b)| bank(a) + SOCKET + bank(b) + 6)
        .max()
        .unwrap_or(SOCKET);
    // Processors go one above another if that makes a board of normal width,
    // and otherwise one behind another.
    let stacked = tallest.saturating_mul(sockets) <= 330;
    let step = mm(board_size::DIMM.0) + 10;

    let (mut cpus, mut dimms) = (Vec::new(), Vec::new());
    let (mut right, mut bottom) = (LEAST, LEAST);
    for (i, &(above, below)) in (0_u16..).zip(&counts) {
        let (x, y) = if stacked {
            (MIDDLE, MARGIN / 2 + i * (tallest + 2))
        } else {
            (MIDDLE.saturating_add(i.saturating_mul(step)), MARGIN / 2)
        };
        let socket_x = x + (mm(board_size::DIMM.0) - SOCKET) / 2;
        let socket_y = y + bank(above) + 3;
        cpus.push([socket_x, socket_y]);
        for (count, at) in [(above, y), (below, socket_y + SOCKET + 3)] {
            if count > 0 {
                dimms.push(DimmBank { at: [x, at], count });
            }
        }
        right = right.max(x + mm(board_size::DIMM.0) + MARGIN);
        bottom = bottom.max(y + tallest + MARGIN / 2);
    }

    // Expansion slots down the rear, with the M.2 sockets after them. A long
    // list runs on in a second column.
    let (mut pcie, mut m2) = (Vec::new(), Vec::new());
    let rows = 16_u16;
    for i in 0..board.pcie_slots.len() as u16 + u16::from(board.m2_slots) {
        let (column, row) = (i / rows, i % rows);
        // Columns past the first go beyond everything else.
        let x = if column == 0 {
            12
        } else {
            right + (column - 1) * 100
        };
        let y = MARGIN + row * 18;
        if usize::from(i) < board.pcie_slots.len() {
            pcie.push([x, y]);
        } else {
            m2.push([x, y]);
        }
        bottom = bottom.max(y + 18 + MARGIN);
    }
    let widest = pcie.iter().chain(&m2).map(|p| p[0] + 100).max();

    BoardLayout {
        size: [right.max(widest.unwrap_or(0)), bottom],
        color: COLOR.to_owned(),
        socket_mm: SOCKET,
        cpus,
        dimms,
        pcie,
        m2,
        details: Vec::new(),
    }
}
