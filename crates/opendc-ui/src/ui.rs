//! Windows, widgets and input.

use std::collections::BTreeMap;

use opendc_render::{Frame, Rgba, SpriteId, WHITE};

use crate::{Font, ICON_SIZE, Piece, Rect, Skin, theme};

/// How long the pointer rests on a widget before its tooltip shows.
pub const TOOLTIP_DELAY_MS: u64 = 500;
const TITLE_HEIGHT: i32 = 13;
const SCROLLBAR: i32 = 9;
const WHEEL_ROWS: i32 = 3;

/// Identifies a window. The game chooses the numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WindowId(pub u32);

/// Identifies a widget between passes: a name, and a number for repeated ones.
/// It must be unique within its window or bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WidgetId(pub &'static str, pub u32);

/// What is under the pointer or owns a widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Surface {
    Bar(u32),
    /// A small thing over the world, under the windows.
    Float(u32),
    Window(WindowId),
}

type Key = (Surface, WidgetId);

/// The input one pass reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Nothing happened; this pass is for drawing.
    Idle,
    /// The main mouse button went down.
    Press,
    Release,
    /// Wheel steps; positive moves toward the start of a list.
    Scroll(i32),
    /// A character typed into the text field that has the keyboard.
    Type(char),
    /// Takes away the last character typed.
    Backspace,
    /// Leaves the text field.
    Done,
    /// Enter: leaves a one-line field, and starts a new line in a longer one.
    Enter,
}

#[derive(Clone, Copy, Debug)]
struct Window {
    id: WindowId,
    rect: Rect,
}

#[derive(Default)]
pub struct Ui {
    screen: (i32, i32),
    /// Bars along the top and bottom edges, which windows stay between.
    margins: (i32, i32),
    pointer: Option<(i32, i32)>,
    /// Open windows, back to front.
    windows: Vec<Window>,
    /// Where the floating things of the latest pass were.
    floating: Vec<(u32, Rect)>,
    /// A window being moved, and where the pointer holds it.
    dragging: Option<(WindowId, (i32, i32))>,
    /// The widget the button went down on.
    active: Option<Key>,
    /// Whether the button went down on the interface, until it comes up.
    captured: bool,
    scroll: BTreeMap<Key, i32>,
    /// The text field that has the keyboard.
    typing: Option<Key>,
    /// The widget under the pointer and since when.
    resting: Option<(Key, u64)>,
    /// Whether anything has been clicked since this was last asked.
    clicked: bool,
}

fn title_bar(window: Rect) -> Rect {
    Rect::new(window.x, window.y, window.w, TITLE_HEIGHT)
}

fn close_box(window: Rect) -> Rect {
    Rect::new(
        window.x + 1,
        window.y + 1,
        TITLE_HEIGHT - 2,
        TITLE_HEIGHT - 2,
    )
}

impl Ui {
    /// `top` and `bottom` are the heights of the bars on those edges.
    pub fn new(top: i32, bottom: i32) -> Self {
        Self {
            margins: (top, bottom),
            ..Self::default()
        }
    }

    pub fn screen(&self) -> (i32, i32) {
        self.screen
    }

    pub fn set_screen(&mut self, screen: (i32, i32)) {
        if screen != self.screen {
            self.screen = screen;
            for i in 0..self.windows.len() {
                self.windows[i].rect = self.keep_on_screen(self.windows[i].rect);
            }
        }
    }

    /// Moves a window so that it is between the bars, or at least so that its
    /// title bar can be reached.
    fn keep_on_screen(&self, mut rect: Rect) -> Rect {
        let (top, bottom) = self.margins;
        rect.x = rect.x.min(self.screen.0 - rect.w).max(0);
        rect.y = rect.y.min(self.screen.1 - bottom - rect.h).max(top);
        rect
    }

    pub fn is_open(&self, id: WindowId) -> bool {
        self.windows.iter().any(|w| w.id == id)
    }

    /// Open windows, back to front. Draw them in this order.
    pub fn windows(&self) -> Vec<WindowId> {
        self.windows.iter().map(|w| w.id).collect()
    }

    pub fn window_rect(&self, id: WindowId) -> Option<Rect> {
        self.windows.iter().find(|w| w.id == id).map(|w| w.rect)
    }

    /// Opens a window, or brings it to the front if it is open.
    pub fn open(&mut self, id: WindowId, (w, h): (i32, i32)) {
        if self.is_open(id) {
            self.raise(id);
            return;
        }
        // Centered, with each further window a little lower and to the right.
        let offset = 14 * self.windows.len() as i32;
        let rect = Rect::new(
            (self.screen.0 - w) / 2 + offset,
            (self.screen.1 - h) / 2 + offset,
            w,
            h,
        );
        let rect = self.keep_on_screen(rect);
        self.windows.push(Window { id, rect });
    }

    /// Like [`Ui::open`], but a window that was closed appears with its
    /// top-left corner at `at`, as far as the screen allows.
    pub fn open_at(&mut self, id: WindowId, (w, h): (i32, i32), (x, y): (i32, i32)) {
        if self.is_open(id) {
            self.raise(id);
            return;
        }
        let rect = self.keep_on_screen(Rect::new(x, y, w, h));
        self.windows.push(Window { id, rect });
    }

    fn set_width(&mut self, id: WindowId, width: i32) {
        if let Some(index) = self.windows.iter().position(|w| w.id == id) {
            let mut rect = self.windows[index].rect;
            let width = width.min(self.screen.0);
            if width != rect.w {
                rect.w = width;
                self.windows[index].rect = self.keep_on_screen(rect);
            }
        }
    }

    pub fn close(&mut self, id: WindowId) {
        self.windows.retain(|w| w.id != id);
        if self.dragging.is_some_and(|(d, _)| d == id) {
            self.dragging = None;
        }
    }

    /// Closes the front window. Returns false if none was open.
    pub fn close_front(&mut self) -> bool {
        match self.windows.last() {
            Some(front) => {
                let id = front.id;
                self.close(id);
                true
            }
            None => false,
        }
    }

    fn raise(&mut self, id: WindowId) {
        if let Some(index) = self.windows.iter().position(|w| w.id == id) {
            let window = self.windows.remove(index);
            self.windows.push(window);
        }
    }

    pub fn pointer_moved(&mut self, pointer: Option<(i32, i32)>) {
        self.pointer = pointer;
        if let (Some((id, grip)), Some(at)) = (self.dragging, pointer)
            && let Some(index) = self.windows.iter().position(|w| w.id == id)
        {
            let mut rect = self.windows[index].rect;
            (rect.x, rect.y) = (at.0 - grip.0, at.1 - grip.1);
            self.windows[index].rect = self.keep_on_screen(rect);
        }
    }

    /// Whether a button or a row was clicked since this was last asked, so
    /// that it can be heard.
    pub fn take_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }

    /// Whether a text field has the keyboard, so that keys are letters and
    /// not shortcuts.
    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    /// Forgets held buttons, for when the game loses focus.
    pub fn release_all(&mut self) {
        self.dragging = None;
        self.active = None;
        self.captured = false;
    }

    fn surface_at(&self, at: (i32, i32)) -> Option<Surface> {
        if let Some(window) = self.windows.iter().rev().find(|w| w.rect.contains(at)) {
            return Some(Surface::Window(window.id));
        }
        if let Some(&(index, _)) = self.floating.iter().rev().find(|f| f.1.contains(at)) {
            return Some(Surface::Float(index));
        }
        let (width, height) = self.screen;
        let (top, bottom) = self.margins;
        if Rect::new(0, 0, width, top).contains(at) {
            Some(Surface::Bar(0))
        } else if Rect::new(0, height - bottom, width, bottom).contains(at) {
            Some(Surface::Bar(1))
        } else {
            None
        }
    }

    /// Whether the mouse belongs to the interface rather than the world.
    pub fn owns_pointer(&self) -> bool {
        self.captured || self.pointer.is_some_and(|p| self.surface_at(p).is_some())
    }

    /// Runs one pass. `build` describes the whole interface: the bars first,
    /// then every window in the order of [`Ui::windows`].
    pub fn pass<R>(
        &mut self,
        event: Event,
        now_ms: u64,
        skin: &Skin,
        frame: &mut Frame,
        build: impl FnOnce(&mut Pass<'_>) -> R,
    ) -> R {
        // Pressing brings a window forward before anything is drawn.
        if event == Event::Press
            && let Some(at) = self.pointer
            && let Some(surface) = self.surface_at(at)
        {
            self.captured = true;
            if let Surface::Window(id) = surface {
                self.raise(id);
                let rect = self.window_rect(id).expect("the window is open");
                if title_bar(rect).contains(at) && !close_box(rect).contains(at) {
                    self.dragging = Some((id, (at.0 - rect.x, at.1 - rect.y)));
                }
            }
        }
        // A press anywhere leaves the text field; pressing a field takes it
        // up again.
        if event == Event::Press {
            self.typing = None;
        }
        let hovered_surface = self
            .pointer
            .and_then(|p| self.surface_at(p))
            .filter(|_| self.dragging.is_none());
        // Where the floating things were is replaced by where they are now.
        self.floating.clear();
        let mut pass = Pass {
            ui: self,
            skin,
            frame,
            event,
            now_ms,
            hovered_surface,
            surface: Surface::Bar(0),
            hovered: None,
            tooltip: None,
            closing: Vec::new(),
            typing_seen: false,
        };
        let result = build(&mut pass);
        pass.finish();
        result
    }
}

/// One run through the interface.
pub struct Pass<'a> {
    ui: &'a mut Ui,
    skin: &'a Skin,
    frame: &'a mut Frame,
    event: Event,
    now_ms: u64,
    hovered_surface: Option<Surface>,
    /// What the widgets being described belong to.
    surface: Surface,
    hovered: Option<Key>,
    tooltip: Option<String>,
    closing: Vec<WindowId>,
    /// Whether the field with the keyboard was drawn.
    typing_seen: bool,
}

impl Pass<'_> {
    pub fn font(&self) -> &Font {
        &self.skin.font
    }

    pub fn screen(&self) -> (i32, i32) {
        self.ui.screen
    }

    /// Open windows, back to front, including any this pass has raised.
    pub fn windows(&self) -> Vec<WindowId> {
        self.ui.windows()
    }

    pub fn fill(&mut self, rect: Rect, color: Rgba) {
        self.frame
            .fill(self.skin.white, rect.x, rect.y, (rect.w, rect.h), color);
    }

    /// A one pixel bevel: raised, or pressed in.
    pub fn bevel(&mut self, rect: Rect, face: Rgba, raised: bool) {
        let (top, bottom) = if raised {
            (theme::LIGHT, theme::DARK)
        } else {
            (theme::DARK, theme::LIGHT)
        };
        self.fill(rect, face);
        self.fill(Rect::new(rect.x, rect.y, rect.w, 1), top);
        self.fill(Rect::new(rect.x, rect.y, 1, rect.h), top);
        self.fill(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), bottom);
        self.fill(Rect::new(rect.right() - 1, rect.y, 1, rect.h), bottom);
    }

    /// Draws one line of text with its top-left corner at `(x, y)`. Links in
    /// it are drawn in the link color.
    pub fn text(&mut self, x: i32, y: i32, text: &str, color: Rgba) {
        self.draw_text(x, y, text, color);
    }

    /// Draws text, and returns each link in it with where it is.
    fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Rgba) -> Vec<(String, Rect)> {
        let mut x = x;
        if !text.contains([crate::skin::LINK_START, crate::skin::LINK_END]) {
            for c in text.chars() {
                let glyph = self.skin.font.glyph(c);
                self.frame.draw(glyph.sprite, x, y + glyph.dy, color);
                x += glyph.width + 1;
            }
            return Vec::new();
        }
        let mut links = Vec::new();
        let mut open: Option<(String, i32)> = None;
        let mut close = |open: &mut Option<(String, i32)>, x: i32| {
            if let Some((id, from)) = open.take() {
                links.push((
                    id,
                    Rect::new(from, y, (x - 1 - from).max(1), Font::HEIGHT + 1),
                ));
            }
        };
        for piece in crate::skin::pieces(text) {
            match piece {
                Piece::Link(id) => {
                    close(&mut open, x);
                    open = Some((id.to_owned(), x));
                }
                Piece::End => close(&mut open, x),
                Piece::Char(c, linked) => {
                    let glyph = self.skin.font.glyph(c);
                    let shade = if linked { theme::LINK } else { color };
                    self.frame.draw(glyph.sprite, x, y + glyph.dy, shade);
                    x += glyph.width + 1;
                }
            }
        }
        close(&mut open, x);
        links
    }

    /// Text whose links can be clicked: they are underlined, and the ID of
    /// the one clicked is returned. Each call needs its own `id`.
    pub fn linked_text(
        &mut self,
        id: WidgetId,
        x: i32,
        y: i32,
        text: &str,
        color: Rgba,
    ) -> Option<String> {
        let mut clicked = None;
        for (i, (link, rect)) in self.draw_text(x, y, text, color).into_iter().enumerate() {
            let widget = WidgetId(id.0, id.1.wrapping_mul(64).wrapping_add(i as u32));
            let (hovered, _, pressed) = self.interact(widget, rect);
            let underline = if hovered { theme::HEADING } else { theme::LINK };
            self.fill(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), underline);
            if pressed {
                self.ui.clicked = true;
                clicked = Some(link);
            }
        }
        clicked
    }

    /// Text at a whole multiple of the font's size, for a figure that should
    /// stand out. Its corner is rounded down to a multiple of `scale`.
    pub fn text_scaled(&mut self, x: i32, y: i32, text: &str, color: Rgba, scale: i32) {
        let zoom = self.frame.zoom;
        self.frame.zoom = zoom * scale as f32;
        self.text(x / scale, y / scale, text, color);
        self.frame.zoom = zoom;
    }

    pub fn text_shadowed(&mut self, x: i32, y: i32, text: &str, color: Rgba) {
        self.text(x + 1, y + 1, text, theme::TEXT_SHADOW);
        self.text(x, y, text, color);
    }

    /// Draws a square icon centered in `rect`.
    pub fn icon(&mut self, rect: Rect, icon: SpriteId) {
        let x = rect.x + (rect.w - ICON_SIZE) / 2;
        let y = rect.y + (rect.h - ICON_SIZE) / 2;
        self.frame.draw(icon, x, y, WHITE);
    }

    /// A raised bar along a screen edge. Widgets after this belong to it.
    /// `index` is 0 for the top bar and 1 for the bottom one.
    pub fn bar(&mut self, index: u32, rect: Rect) {
        self.surface = Surface::Bar(index);
        self.bevel(rect, theme::FACE, true);
    }

    /// A raised box over the world, under the windows, such as a label on
    /// the map. Widgets after this belong to it. Each in a pass needs its own
    /// `index`, and all come before the windows.
    pub fn float(&mut self, index: u32, rect: Rect) {
        self.surface = Surface::Float(index);
        self.ui.floating.push((index, rect));
        self.bevel(rect, theme::FACE, true);
    }

    /// An area that takes the pointer from the world but draws nothing:
    /// widgets after this belong to it. A menu that covers the whole screen
    /// makes one, so that nothing under it can be clicked. Each in a pass needs
    /// its own `index`, and all come before the windows.
    pub fn panel(&mut self, index: u32, rect: Rect) {
        self.surface = Surface::Float(index);
        self.ui.floating.push((index, rect));
    }

    fn is_hovered(&self, rect: Rect) -> bool {
        self.hovered_surface == Some(self.surface)
            && self.ui.pointer.is_some_and(|p| rect.contains(p))
    }

    /// Tracks the pointer and button over a widget. Returns whether it is
    /// hovered, held down and clicked.
    fn interact(&mut self, id: WidgetId, rect: Rect) -> (bool, bool, bool) {
        let key = (self.surface, id);
        let hovered = self.is_hovered(rect);
        if hovered {
            self.hovered = Some(key);
            if self.event == Event::Press {
                self.ui.active = Some(key);
            }
        }
        let active = self.ui.active == Some(key);
        let clicked = hovered && active && self.event == Event::Release;
        (hovered, hovered && active, clicked)
    }

    fn button_frame(&mut self, id: WidgetId, rect: Rect, on: bool, tooltip: &str) -> (bool, i32) {
        let (hovered, held, clicked) = self.interact(id, rect);
        let down = on || held;
        let face = if down {
            theme::FACE_PRESSED
        } else if hovered {
            theme::FACE_HOVER
        } else {
            theme::FACE
        };
        self.bevel(rect, face, !down);
        if hovered && !tooltip.is_empty() {
            self.tooltip = Some(tooltip.to_owned());
        }
        // What is on the button moves with it.
        (clicked, i32::from(down))
    }

    /// A button with a text label. `on` keeps it pressed in. Returns whether
    /// it was clicked.
    pub fn button(
        &mut self,
        id: WidgetId,
        rect: Rect,
        label: &str,
        on: bool,
        tooltip: &str,
    ) -> bool {
        let (clicked, shift) = self.button_frame(id, rect, on, tooltip);
        self.ui.clicked |= clicked;
        let label = self.skin.font.fit(label, rect.w - 4);
        let x = rect.x + (rect.w - self.skin.font.width(&label)) / 2 + shift;
        let y = rect.y + (rect.h - 7) / 2 + shift;
        self.text(x, y, &label, theme::TEXT);
        clicked
    }

    pub fn icon_button(
        &mut self,
        id: WidgetId,
        rect: Rect,
        icon: SpriteId,
        on: bool,
        tooltip: &str,
    ) -> bool {
        let (clicked, shift) = self.button_frame(id, rect, on, tooltip);
        self.ui.clicked |= clicked;
        self.icon(
            Rect::new(rect.x + shift, rect.y + shift, rect.w, rect.h),
            icon,
        );
        clicked
    }

    /// A box that text can be typed into, holding no more than `most`
    /// characters. Clicking it takes the keyboard; Enter, Escape or a click
    /// elsewhere gives it back. Returns whether it has the keyboard.
    pub fn text_field(
        &mut self,
        id: WidgetId,
        rect: Rect,
        text: &mut String,
        most: usize,
        tooltip: &str,
    ) -> bool {
        let key = (self.surface, id);
        let (hovered, _, _) = self.interact(id, rect);
        if hovered {
            if self.event == Event::Press {
                self.ui.typing = Some(key);
            }
            self.hint(tooltip);
        }
        let mut focused = self.ui.typing == Some(key);
        if focused {
            match self.event {
                Event::Type(c) if !c.is_control() && text.chars().count() < most => {
                    text.push(c);
                }
                Event::Backspace => {
                    text.pop();
                }
                Event::Done | Event::Enter => {
                    self.ui.typing = None;
                    focused = false;
                }
                _ => {}
            }
        }
        self.typing_seen |= focused;
        let face = if focused {
            theme::TOOLTIP
        } else if hovered {
            theme::FACE_HOVER
        } else {
            theme::WELL
        };
        self.bevel(rect, face, false);
        // The end of a long text stays in sight.
        let room = rect.w - 10;
        let mut shown = text.as_str();
        while self.skin.font.width(shown) > room {
            let mut chars = shown.chars();
            chars.next();
            shown = chars.as_str();
        }
        let y = rect.y + (rect.h - 7) / 2;
        self.text(rect.x + 4, y, shown, theme::TEXT);
        if focused {
            let x = rect.x + 5 + self.skin.font.width(shown);
            self.fill(Rect::new(x, y - 1, 1, 9), theme::TEXT);
        }
        focused
    }

    /// Gives the keyboard to a text box of this window, as if it was clicked.
    pub fn take_keyboard(&mut self, id: WidgetId) {
        self.ui.typing = Some((self.surface, id));
    }

    /// Whether Enter was pressed this frame.
    pub fn entered(&self) -> bool {
        self.event == Event::Enter
    }

    /// A box for several lines of text. Enter starts a new line and Escape
    /// or a click elsewhere gives the keyboard back. While it has the
    /// keyboard the end of the text is in sight; otherwise the start is.
    /// Returns whether it has the keyboard.
    pub fn text_area(
        &mut self,
        id: WidgetId,
        rect: Rect,
        text: &mut String,
        most: usize,
        tooltip: &str,
    ) -> bool {
        let key = (self.surface, id);
        let (hovered, _, _) = self.interact(id, rect);
        if hovered {
            if self.event == Event::Press {
                self.ui.typing = Some(key);
            }
            self.hint(tooltip);
        }
        let mut focused = self.ui.typing == Some(key);
        if focused {
            match self.event {
                Event::Type(c) if !c.is_control() && text.chars().count() < most => {
                    text.push(c);
                }
                Event::Enter if text.chars().count() < most => text.push('\n'),
                Event::Backspace => {
                    text.pop();
                }
                Event::Done => {
                    self.ui.typing = None;
                    focused = false;
                }
                _ => {}
            }
        }
        self.typing_seen |= focused;
        let face = if focused { theme::TOOLTIP } else { theme::WELL };
        self.bevel(rect, face, false);
        let room = rect.w - 10;
        let mut lines: Vec<String> = Vec::new();
        for line in text.split('\n') {
            lines.extend(self.skin.font.wrap(line, room));
        }
        let rows = ((rect.h - 6) / 10).max(1) as usize;
        let first = if focused {
            lines.len().saturating_sub(rows)
        } else {
            0
        };
        for (n, line) in lines.iter().skip(first).take(rows).enumerate() {
            self.text(rect.x + 4, rect.y + 4 + n as i32 * 10, line, theme::TEXT);
        }
        if focused {
            let last = lines.last().map_or("", String::as_str);
            let n = (lines.len() - first).saturating_sub(1) as i32;
            let x = rect.x + 5 + self.skin.font.width(last);
            self.fill(Rect::new(x, rect.y + 3 + n * 10, 1, 9), theme::TEXT);
        }
        focused
    }

    /// An area that can be clicked but draws nothing, for widgets the game
    /// draws itself. Returns whether it is hovered and whether it was
    /// clicked.
    pub fn region(&mut self, id: WidgetId, rect: Rect, tooltip: &str) -> (bool, bool) {
        let (hovered, _, clicked) = self.interact(id, rect);
        if hovered {
            self.hint(tooltip);
        }
        (hovered, clicked)
    }

    /// An area that a box can be pulled across. While it is held, returns the
    /// corner it started from, kept in `from`, and where the pointer is now,
    /// and whether it has just been let go.
    pub fn drag_box(
        &mut self,
        id: WidgetId,
        area: Rect,
        from: &mut Option<(i32, i32)>,
    ) -> Option<(Rect, bool)> {
        let key = (self.surface, id);
        let (hovered, _, _) = self.interact(id, area);
        if hovered && self.event == Event::Press {
            *from = self.ui.pointer;
        }
        if self.ui.active != Some(key) {
            *from = None;
        }
        let start = (*from)?;
        let now = self.ui.pointer.unwrap_or(start);
        let rect = Rect::new(
            start.0.min(now.0),
            start.1.min(now.1),
            (now.0 - start.0).abs() + 1,
            (now.1 - start.1).abs() + 1,
        );
        let let_go = self.event == Event::Release;
        if let_go {
            self.ui.clicked = true;
            *from = None;
        }
        Some((rect, let_go))
    }

    /// A handle that is pulled sideways. Returns whether it is hovered,
    /// where the pointer is across the screen for as long as it is held, and
    /// whether it has just been let go.
    pub fn handle(&mut self, id: WidgetId, rect: Rect, tooltip: &str) -> (bool, Option<i32>, bool) {
        let key = (self.surface, id);
        let (hovered, _, _) = self.interact(id, rect);
        if hovered {
            self.hint(tooltip);
        }
        let held = self.ui.active == Some(key);
        let at = self.ui.pointer.filter(|_| held).map(|p| p.0);
        (hovered, at, held && self.event == Event::Release)
    }

    /// Makes an open window this wide, as far as the screen allows, and moves
    /// it over if it would stick out. Call it before [`Pass::window`].
    pub fn set_window_width(&mut self, id: WindowId, width: i32) {
        self.ui.set_width(id, width);
    }

    /// Sets the tooltip for whatever is under the pointer. Call it only for a
    /// widget that is hovered, such as a row of a list.
    pub fn hint(&mut self, tooltip: &str) {
        if !tooltip.is_empty() {
            self.tooltip = Some(tooltip.to_owned());
        }
    }

    /// Draws a window's frame and title bar, and returns the area for its
    /// contents. Widgets after this belong to the window. The window must be
    /// open.
    pub fn window(&mut self, id: WindowId, title: &str, color: Rgba) -> Rect {
        self.surface = Surface::Window(id);
        let rect = self.ui.window_rect(id).unwrap_or_default();
        self.fill(
            Rect::new(rect.x - 1, rect.y - 1, rect.w + 2, rect.h + 2),
            theme::OUTLINE,
        );
        self.bevel(rect, theme::FACE, true);
        let bar = title_bar(rect);
        self.bevel(bar, color, true);
        let close = close_box(rect);
        let (hovered, held, clicked) = self.interact(WidgetId("window.close", 0), close);
        let face = if hovered {
            theme::FACE_HOVER
        } else {
            theme::FACE
        };
        self.bevel(close, face, !held);
        self.text(close.x + 3, close.y + 2, "x", theme::TEXT);
        if clicked {
            self.closing.push(id);
        }
        let title = self.skin.font.fit(title, bar.w - 2 * TITLE_HEIGHT - 4);
        let x = bar.x + (bar.w - self.skin.font.width(&title)) / 2;
        self.text_shadowed(x, bar.y + 3, &title, theme::TEXT_LIGHT);
        Rect::new(
            rect.x + 4,
            rect.y + TITLE_HEIGHT + 3,
            rect.w - 8,
            rect.h - TITLE_HEIGHT - 7,
        )
    }

    /// A scrolling list of equally tall rows. `draw` is given each visible
    /// row's index and area, and whether the pointer is on it. Returns the row
    /// that was clicked.
    pub fn list(
        &mut self,
        id: WidgetId,
        rect: Rect,
        row_height: i32,
        rows: usize,
        selected: Option<usize>,
        mut draw: impl FnMut(&mut Self, usize, Rect, bool),
    ) -> Option<usize> {
        self.bevel(rect, theme::WELL, false);
        let inner = rect.inset(1);
        let visible = (inner.h / row_height).max(1) as usize;
        let last_start = rows.saturating_sub(visible) as i32;
        let key = (self.surface, id);
        let mut start = self.ui.scroll.get(&key).copied().unwrap_or(0);
        if let Event::Scroll(steps) = self.event
            && self.is_hovered(rect)
        {
            start -= steps * WHEEL_ROWS;
        }

        let mut width = inner.w;
        if last_start > 0 {
            width -= SCROLLBAR;
            let track = Rect::new(inner.right() - SCROLLBAR, inner.y, SCROLLBAR, inner.h);
            let thumb_height = (track.h * visible as i32 / rows as i32).max(8);
            let travel = (track.h - thumb_height).max(1);
            let bar = WidgetId(id.0, id.1 ^ 0x8000_0000);
            let (hovered, _, _) = self.interact(bar, track);
            // The thumb follows the pointer for as long as the button is held,
            // even if the pointer leaves the track.
            if self.ui.active == Some((self.surface, bar))
                && let Some((_, y)) = self.ui.pointer
            {
                let offset = (y - track.y - thumb_height / 2).clamp(0, travel);
                start = (offset * last_start + travel / 2) / travel;
            }
            start = start.clamp(0, last_start);
            let thumb = Rect::new(
                track.x,
                track.y + travel * start / last_start,
                track.w,
                thumb_height,
            );
            self.fill(track, theme::FACE_PRESSED);
            let face = if hovered {
                theme::FACE_HOVER
            } else {
                theme::FACE
            };
            self.bevel(thumb, face, true);
        }
        start = start.clamp(0, last_start);
        self.ui.scroll.insert(key, start);

        let mut clicked = None;
        for (line, index) in (start as usize..rows).take(visible).enumerate() {
            let row = Rect::new(
                inner.x,
                inner.y + line as i32 * row_height,
                width,
                row_height,
            );
            let (hovered, _, pressed) = self.interact(WidgetId(id.0, index as u32), row);
            if pressed {
                clicked = Some(index);
                self.ui.clicked = true;
            }
            if selected == Some(index) {
                self.fill(row, theme::SELECTED);
            } else if hovered && selected.is_some() {
                self.fill(row, theme::ROW_HOVER);
            }
            draw(self, index, row, hovered);
        }
        clicked
    }

    /// Returns a list to its top.
    pub fn scroll_to_top(&mut self, id: WidgetId) {
        self.ui.scroll.remove(&(self.surface, id));
    }

    /// Scrolls a list so that `row` is at the top, or as near as it can be.
    pub fn scroll_to(&mut self, id: WidgetId, row: usize) {
        let row = i32::try_from(row).unwrap_or(i32::MAX);
        self.ui.scroll.insert((self.surface, id), row);
    }

    fn finish(mut self) {
        // The tooltip waits until the pointer has rested on one widget.
        match (self.hovered, self.ui.resting) {
            (Some(now), Some((before, _))) if now == before => {}
            (Some(now), _) => self.ui.resting = Some((now, self.now_ms)),
            (None, _) => self.ui.resting = None,
        }
        let rested = self
            .ui
            .resting
            .is_some_and(|(_, since)| self.now_ms.saturating_sub(since) >= TOOLTIP_DELAY_MS);
        if rested
            && let Some(text) = self.tooltip.take()
            && let Some((px, py)) = self.ui.pointer
        {
            let (width, height) = self.ui.screen;
            let lines = self.skin.font.wrap(&text, 180);
            let w = lines
                .iter()
                .map(|l| self.skin.font.width(l))
                .max()
                .unwrap_or(0)
                + 6;
            let h = lines.len() as i32 * Font::LINE + 3;
            let x = (px + 4).min(width - w - 1).max(0);
            // Below the pointer if there is room, otherwise above.
            let y = if py + 14 + h <= height {
                py + 14
            } else {
                (py - h - 4).max(0)
            };
            let area = Rect::new(x, y, w, h);
            self.fill(Rect::new(x - 1, y - 1, w + 2, h + 2), theme::OUTLINE);
            self.fill(area, theme::TOOLTIP);
            for (i, line) in lines.iter().enumerate() {
                self.text(x + 3, y + 3 + i as i32 * Font::LINE, line, theme::TEXT);
            }
        }
        // A field that is no longer shown cannot be typed into.
        if !self.typing_seen {
            self.ui.typing = None;
        }
        for id in std::mem::take(&mut self.closing) {
            self.ui.close(id);
        }
        if self.event == Event::Release {
            self.ui.release_all();
        }
    }
}

#[cfg(test)]
mod tests;
