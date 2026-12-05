use std::collections::BTreeMap;

use opendc_render::{AtlasBuilder, Image};

use super::*;
use crate::Glyph;

/// A font whose glyphs are all five pixels wide.
fn skin() -> Skin {
    let sprite = AtlasBuilder::default().add(Image::new(1, 1));
    let glyph = Glyph {
        sprite,
        width: 5,
        dy: 0,
    };
    Skin {
        white: sprite,
        font: Font::new(BTreeMap::new(), glyph),
    }
}

const A: WindowId = WindowId(1);
const B: WindowId = WindowId(2);
const BUTTON: Rect = Rect::new(10, 2, 20, 16);

struct Harness {
    ui: Ui,
    skin: Skin,
}

impl Harness {
    fn new() -> Self {
        let mut ui = Ui::new(20, 14);
        ui.set_screen((400, 300));
        Self { ui, skin: skin() }
    }

    fn run<R>(&mut self, event: Event, now: u64, build: impl FnOnce(&mut Pass<'_>) -> R) -> R {
        let mut frame = Frame::new([0; 4], 1);
        self.ui.pass(event, now, &self.skin, &mut frame, build)
    }

    /// A pass over a top bar with one button, and the open windows.
    fn standard(&mut self, event: Event) -> bool {
        let windows = self.ui.windows();
        self.run(event, 0, |pass| {
            pass.bar(0, Rect::new(0, 0, 400, 20));
            let clicked = pass.button(WidgetId("b", 0), BUTTON, "go", false, "tip");
            for id in windows {
                pass.window(id, "title", theme::TITLE_BLUE);
            }
            clicked
        })
    }

    /// Presses at one place and releases at another.
    fn click(&mut self, press: (i32, i32), release: (i32, i32)) -> bool {
        self.ui.pointer_moved(Some(press));
        let early = self.standard(Event::Press);
        self.ui.pointer_moved(Some(release));
        let late = self.standard(Event::Release);
        assert!(!early, "buttons act on release");
        late
    }
}

#[test]
fn a_button_clicks_only_when_pressed_and_released_on_it() {
    let mut h = Harness::new();
    assert!(h.click((15, 5), (16, 6)));
    assert!(!h.click((15, 5), (100, 100)));
    assert!(!h.click((100, 100), (15, 5)));
}

#[test]
fn the_interface_keeps_the_mouse_from_the_world() {
    let mut h = Harness::new();
    h.ui.pointer_moved(Some((200, 150)));
    assert!(!h.ui.owns_pointer());
    h.ui.pointer_moved(Some((200, 5)));
    assert!(h.ui.owns_pointer(), "top bar");
    h.ui.pointer_moved(Some((200, 295)));
    assert!(h.ui.owns_pointer(), "bottom bar");
    // A press on the interface keeps the mouse until it is released.
    h.standard(Event::Press);
    h.ui.pointer_moved(Some((200, 150)));
    assert!(h.ui.owns_pointer());
    h.standard(Event::Release);
    assert!(!h.ui.owns_pointer());
}

#[test]
fn windows_cover_what_is_below_them() {
    let mut h = Harness::new();
    h.ui.open(A, (400, 266));
    // Move the window over the button by dragging its title bar up. It cannot
    // pass the top bar, so the button stays reachable.
    let rect = h.ui.window_rect(A).unwrap();
    h.ui.pointer_moved(Some((rect.x + 50, rect.y + 3)));
    h.standard(Event::Press);
    h.ui.pointer_moved(Some((rect.x + 50, -40)));
    h.standard(Event::Release);
    assert_eq!(h.ui.window_rect(A).unwrap().y, 20);
    assert!(h.click((15, 5), (15, 5)));
}

#[test]
fn pressing_a_window_brings_it_forward_and_x_closes_it() {
    let mut h = Harness::new();
    h.ui.open(A, (100, 80));
    h.ui.open(B, (100, 80));
    assert_eq!(h.ui.windows(), [A, B]);
    let a = h.ui.window_rect(A).unwrap();
    h.click((a.x + 3, a.y + 40), (a.x + 3, a.y + 40));
    assert_eq!(h.ui.windows(), [B, A]);
    let close = close_box(a);
    h.click((close.x + 2, close.y + 2), (close.x + 2, close.y + 2));
    assert_eq!(h.ui.windows(), [B]);
    assert!(h.ui.close_front());
    assert!(!h.ui.close_front());
}

#[test]
fn windows_stay_on_screen_when_it_shrinks() {
    let mut h = Harness::new();
    h.ui.open(A, (100, 80));
    h.ui.set_screen((120, 140));
    let rect = h.ui.window_rect(A).unwrap();
    assert!(rect.x >= 0 && rect.right() <= 120);
    assert!(rect.y >= 20 && rect.bottom() <= 126);
}

#[test]
fn the_tooltip_waits_for_the_pointer_to_rest() {
    let mut h = Harness::new();
    h.ui.pointer_moved(Some((15, 5)));
    let mut count = |now| {
        let mut frame = Frame::new([0; 4], 1);
        h.ui.pass(Event::Idle, now, &h.skin, &mut frame, |pass| {
            pass.bar(0, Rect::new(0, 0, 400, 20));
            pass.button(WidgetId("b", 0), BUTTON, "go", false, "tip");
        });
        frame.quads().len()
    };
    let without = count(1000);
    assert_eq!(count(1000 + TOOLTIP_DELAY_MS - 1), without);
    assert!(count(1000 + TOOLTIP_DELAY_MS) > without);
}

const LIST: Rect = Rect::new(0, 30, 100, 102);

/// A pass over a 100 row list showing 10 rows. Returns the visible rows and
/// the clicked one.
fn list(h: &mut Harness, event: Event) -> (Vec<usize>, Option<usize>) {
    h.run(event, 0, |pass| {
        // Lists work in windows and bars alike; use the world-free top bar.
        pass.surface = Surface::Window(A);
        let mut seen = Vec::new();
        let clicked = pass.list(WidgetId("l", 0), LIST, 10, 100, None, |_, i, _, _| {
            seen.push(i);
        });
        (seen, clicked)
    })
}

#[test]
fn lists_scroll_with_the_wheel_and_the_scrollbar() {
    let mut h = Harness::new();
    h.ui.open(A, (300, 200));
    // Place the pointer using the window's real position.
    h.ui.windows[0].rect = Rect::new(0, 20, 300, 200);
    h.ui.pointer_moved(Some((20, 35)));
    assert_eq!(list(&mut h, Event::Idle).0, (0..10).collect::<Vec<_>>());
    assert_eq!(list(&mut h, Event::Scroll(-1)).0[0], 3);
    assert_eq!(list(&mut h, Event::Scroll(50)).0[0], 0);
    assert_eq!(list(&mut h, Event::Scroll(-500)).0[0], 90);
    list(&mut h, Event::Scroll(500));
    // Click the third row.
    h.ui.pointer_moved(Some((20, 30 + 1 + 25)));
    list(&mut h, Event::Press);
    assert_eq!(list(&mut h, Event::Release).1, Some(2));
    // Drag the scrollbar to the bottom, leaving it sideways.
    h.ui.pointer_moved(Some((LIST.right() - 4, 40)));
    list(&mut h, Event::Press);
    h.ui.pointer_moved(Some((LIST.right() + 60, 299)));
    assert_eq!(list(&mut h, Event::Idle).0[0], 90);
}

#[test]
fn text_is_wrapped_and_cut_to_width() {
    let font = skin().font;
    // Each letter takes six pixels, less one at the end.
    assert_eq!(font.width("abc"), 17);
    assert_eq!(font.wrap("aa bb cc", 29), ["aa bb", "cc"]);
    assert_eq!(
        font.wrap("abcdefgh\n\nx", 17),
        ["abc", "def", "gh", "", "x"]
    );
    assert_eq!(font.fit("abcdefgh", 100), "abcdefgh");
    assert_eq!(font.fit("abcdefgh", 29), "ab...");
    assert_eq!(font.fit("abcdefgh", 2), "");
}

#[test]
fn a_text_field_takes_the_keyboard_when_clicked() {
    let mut h = Harness::new();
    let field = Rect::new(100, 100, 80, 14);
    let mut text = String::from("Web");
    let run = |h: &mut Harness, event, text: &mut String| {
        h.run(event, 0, |pass| {
            pass.text_field(WidgetId("f", 0), field, text, 5, "")
        })
    };
    run(&mut h, Event::Type('x'), &mut text);
    assert_eq!((text.as_str(), h.ui.typing()), ("Web", false));
    // Fields live in windows or bars, so give it a bar to be on.
    let run = |h: &mut Harness, event, text: &mut String| {
        h.run(event, 0, |pass| {
            pass.bar(0, Rect::new(0, 0, 400, 20));
            pass.text_field(WidgetId("f", 0), Rect::new(10, 2, 80, 14), text, 5, "")
        })
    };
    h.ui.pointer_moved(Some((20, 8)));
    assert!(run(&mut h, Event::Press, &mut text));
    run(&mut h, Event::Release, &mut text);
    for c in "abc".chars() {
        run(&mut h, Event::Type(c), &mut text);
    }
    assert_eq!(text, "Webab", "no longer than allowed");
    run(&mut h, Event::Backspace, &mut text);
    assert_eq!(text, "Weba");
    assert!(!run(&mut h, Event::Done, &mut text));
    assert!(!h.ui.typing());
    // A field that is not drawn gives the keyboard back.
    run(&mut h, Event::Press, &mut text);
    assert!(h.ui.typing());
    h.run(Event::Idle, 0, |_| {});
    assert!(!h.ui.typing());
}

#[test]
fn links_take_no_room_of_their_own_and_wrap_whole() {
    let font = skin().font;
    let text = format!("a {} c", crate::link("term", "bb bb"));
    // Each letter is 5 wide with 1 between: "a bb bb c" is 9 letters.
    assert_eq!(font.width(&text), 9 * 6 - 1);
    assert_eq!(crate::plain(&text), "a bb bb c");
    // Broken over two lines, the link goes on in the second.
    let lines = font.wrap(&text, 4 * 6);
    assert_eq!(
        lines.iter().map(|l| crate::plain(l)).collect::<Vec<_>>(),
        ["a bb", "bb c"]
    );
    for line in &lines {
        let opens = crate::pieces(line)
            .iter()
            .filter(|p| matches!(p, crate::Piece::Link("term")))
            .count();
        assert_eq!(opens, 1, "{line:?}");
    }
    assert_eq!(font.fit(&text, 5 * 6), "a...");
}

#[test]
fn a_link_is_clicked_by_its_words() {
    let mut h = Harness::new();
    h.ui.open(A, (200, 100));
    let rect = h.ui.window_rect(A).unwrap();
    let text = format!("see {} here", crate::link("term", "this"));
    let run = |h: &mut Harness, event| {
        h.run(event, 0, |pass| {
            pass.window(A, "title", theme::TITLE_BLUE);
            pass.linked_text(
                WidgetId("t", 0),
                rect.x + 10,
                rect.y + 30,
                &text,
                theme::TEXT,
            )
        })
    };
    // "see " is four letters of six pixels.
    let on_link = (rect.x + 10 + 4 * 6 + 2, rect.y + 34);
    h.ui.pointer_moved(Some(on_link));
    assert_eq!(run(&mut h, Event::Press), None);
    assert_eq!(run(&mut h, Event::Release).as_deref(), Some("term"));
    h.ui.pointer_moved(Some((rect.x + 12, rect.y + 34)));
    assert_eq!(run(&mut h, Event::Press), None);
    assert_eq!(run(&mut h, Event::Release), None);
}
