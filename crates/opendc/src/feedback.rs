//! Feedback from players: a new GitHub issue, filled in, opened in the
//! browser. The game files nothing itself, as that would need a GitHub login
//! built into a public game: the player looks it over and sends it from their
//! own account.

use std::io;

/// Most characters of the player's own text that go into the link: GitHub
/// refuses links much longer than a few thousand characters.
pub const MOST_TEXT: usize = 2500;
/// Most characters of the title.
pub const MOST_TITLE: usize = 80;

/// What the player is telling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Bug,
    Idea,
    Other,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Bug, Self::Idea, Self::Other];

    pub fn key(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Idea => "idea",
            Self::Other => "other",
        }
    }
}

/// The address of a new issue on `repo` (owner/name), under the feedback
/// template, with its title and text filled in.
pub fn issue_url(repo: &str, title: &str, body: &str) -> String {
    format!(
        "https://github.com/{repo}/issues/new?template=feedback.md&title={}&body={}",
        encode(title),
        encode(body)
    )
}

/// Text made safe for a query: every byte but letters, digits and `-_.~` as
/// `%XX`.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Cuts text to at most `most` characters, on a character boundary.
pub fn cut(text: &str, most: usize) -> &str {
    match text.char_indices().nth(most) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// Opens a web address in the computer's browser.
pub fn open_link(url: &str) -> io::Result<()> {
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(url).spawn()?;
    // Waited for elsewhere, so that it leaves nothing behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_carries_title_and_text_safely() {
        let url = issue_url("me/game", "Fans & noise?", "Line one\nzwei: ü #1");
        assert_eq!(
            url,
            "https://github.com/me/game/issues/new?template=feedback.md\
             &title=Fans%20%26%20noise%3F&body=Line%20one%0Azwei%3A%20%C3%BC%20%231"
        );
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        assert_eq!(cut("äöü", 2), "äö");
        assert_eq!(cut("ab", 5), "ab");
    }
}
