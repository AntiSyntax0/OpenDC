//! A small pixel window toolkit in the manner of OpenTTD.
//!
//! Widgets are immediate: the game describes its whole interface in a *pass*,
//! and runs one pass for each input event and one to draw. Windows, scroll
//! positions and what is being pressed are remembered by [`Ui`] in between.
//! All positions are interface pixels, which the game scales up as a whole.

mod geometry;
mod skin;
pub mod theme;
mod ui;

pub use geometry::Rect;
pub use skin::{Font, Glyph, ICON_SIZE, Piece, Skin, link, pieces, plain};
pub use ui::{Event, Pass, TOOLTIP_DELAY_MS, Ui, WidgetId, WindowId};
