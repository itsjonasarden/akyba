//! A terminal's screen, scrollback and modes as the bytes that draw them again: what a phone gets
//! when it opens a pane mid-session, before the pane's live output. Fed to an empty terminal of the
//! same size, they rebuild the same grid.
//!
//! Not carried over: the main screen's scrollback while a full-screen program (the alternate
//! screen) is up, which alacritty keeps out of reach; the scroll region; character sets; and a wrap
//! pending at the last column. A program redraws all of these the next time it draws.

use std::fmt::Write as _;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions as _;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};

/// The flags a cell's look depends on; the others say how it sits on the grid.
const STYLE: Flags = Flags::INVERSE
    .union(Flags::BOLD)
    .union(Flags::ITALIC)
    .union(Flags::DIM)
    .union(Flags::HIDDEN)
    .union(Flags::STRIKEOUT)
    .union(Flags::ALL_UNDERLINES);

/// The bytes that draw `term` again in an empty terminal of its size, with all its scrollback.
pub fn replay<T: EventListener>(term: &Term<T>) -> Vec<u8> {
    replay_with_history(term, usize::MAX)
}

/// The same, with at most the last `history` lines of scrollback above the screen: a phone needs
/// enough to scroll back through, not all ten thousand.
pub fn replay_with_history<T: EventListener>(term: &Term<T>, history: usize) -> Vec<u8> {
    // A full reset first, so a client that showed something else starts clean.
    let mut out = String::from("\x1bc");
    let alternate = term.mode().contains(TermMode::ALT_SCREEN);
    if alternate {
        out.push_str("\x1b[?1049h");
    }
    let grid = term.grid();
    let kept = i32::try_from(history.min(term.history_size())).unwrap_or(i32::MAX);
    let first = if alternate { Line(0) } else { Line(-kept).max(term.topmost_line()) };
    let last = term.bottommost_line();
    let last_column = term.last_column();
    let mut pen = Pen::default();
    for line in first.0..=last.0 {
        let row = &grid[Line(line)];
        // A row the text ran on from is written whole, so the terminal wraps it the same way.
        let wraps = row[last_column].flags.contains(Flags::WRAPLINE);
        let end = if wraps {
            term.columns()
        } else {
            (0..term.columns()).rev().find(|&column| !is_blank(&row[Column(column)])).map_or(0, |column| column + 1)
        };
        for column in 0..end {
            let cell = &row[Column(column)];
            // The second half of a wide character, and the gap left where one didn't fit: the
            // terminal makes both itself when the character is written.
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            pen.take(&mut out, Pen::of(cell));
            out.push(if cell.c == '\0' { ' ' } else { cell.c });
            out.extend(cell.zerowidth().into_iter().flatten());
        }
        if !wraps && line != last.0 {
            // Plain before the new line: a background left on would colour the row a scroll opens.
            pen.take(&mut out, Pen::default());
            out.push_str("\r\n");
        }
    }
    pen.take(&mut out, Pen::default());

    let cursor = &grid.cursor;
    let _ = write!(out, "\x1b[{};{}H", cursor.point.line.0 + 1, cursor.point.column.0 + 1);
    // What the program writes next without saying how looks the way it would have.
    pen.take(&mut out, Pen::of(&cursor.template));
    modes(&mut out, *term.mode());
    let style = term.cursor_style();
    let shape = match style.shape {
        CursorShape::Block | CursorShape::HollowBlock | CursorShape::Hidden => 1,
        CursorShape::Underline => 3,
        CursorShape::Beam => 5,
    };
    let _ = write!(out, "\x1b[{} q", if style.blinking { shape } else { shape + 1 });
    out.into_bytes()
}

/// Space that only fills the row: nothing drawn, no colour, no link.
fn is_blank(cell: &Cell) -> bool {
    matches!(cell.c, ' ' | '\0')
        && cell.bg == Color::Named(NamedColor::Background)
        && !cell.flags.intersects(STYLE)
        && cell.hyperlink().is_none()
        && cell.zerowidth().is_none()
}

/// The modes programs turn on and off, set as they are.
fn modes(out: &mut String, mode: TermMode) {
    let private = [
        (TermMode::APP_CURSOR, 1),
        (TermMode::ORIGIN, 6),
        (TermMode::MOUSE_REPORT_CLICK, 1000),
        (TermMode::MOUSE_DRAG, 1002),
        (TermMode::MOUSE_MOTION, 1003),
        (TermMode::FOCUS_IN_OUT, 1004),
        (TermMode::UTF8_MOUSE, 1005),
        (TermMode::SGR_MOUSE, 1006),
        (TermMode::ALTERNATE_SCROLL, 1007),
        (TermMode::URGENCY_HINTS, 1042),
        (TermMode::BRACKETED_PASTE, 2004),
    ];
    for (flag, number) in private {
        if mode.contains(flag) {
            let _ = write!(out, "\x1b[?{number}h");
        }
    }
    // On unless turned off, unlike the rest.
    if !mode.contains(TermMode::ALTERNATE_SCROLL) {
        out.push_str("\x1b[?1007l");
    }
    if !mode.contains(TermMode::LINE_WRAP) {
        out.push_str("\x1b[?7l");
    }
    if !mode.contains(TermMode::SHOW_CURSOR) {
        out.push_str("\x1b[?25l");
    }
    if mode.contains(TermMode::INSERT) {
        out.push_str("\x1b[4h");
    }
    if mode.contains(TermMode::LINE_FEED_NEW_LINE) {
        out.push_str("\x1b[20h");
    }
    if mode.contains(TermMode::APP_KEYPAD) {
        out.push_str("\x1b=");
    }
    // The kitty keyboard flags, in the order the protocol numbers them.
    let kitty = [
        (TermMode::DISAMBIGUATE_ESC_CODES, 1),
        (TermMode::REPORT_EVENT_TYPES, 2),
        (TermMode::REPORT_ALTERNATE_KEYS, 4),
        (TermMode::REPORT_ALL_KEYS_AS_ESC, 8),
        (TermMode::REPORT_ASSOCIATED_TEXT, 16),
    ]
    .into_iter()
    .filter(|(flag, _)| mode.contains(*flag))
    .map(|(_, bit)| bit)
    .sum::<u8>();
    if kitty != 0 {
        let _ = write!(out, "\x1b[>{kitty}u");
    }
}

/// How text is drawn: what the terminal carries from one character to the next.
#[derive(Clone, PartialEq, Default)]
struct Pen {
    fg: Option<Color>,
    bg: Option<Color>,
    flags: Option<Flags>,
    underline: Option<Color>,
    /// The link's id and address.
    link: Option<(String, String)>,
}

impl Pen {
    fn of(cell: &Cell) -> Self {
        Self {
            fg: Some(cell.fg).filter(|color| *color != Color::Named(NamedColor::Foreground)),
            bg: Some(cell.bg).filter(|color| *color != Color::Named(NamedColor::Background)),
            flags: Some(cell.flags & STYLE).filter(|flags| !flags.is_empty()),
            underline: cell.underline_color(),
            link: cell.hyperlink().map(|link| (link.id().to_owned(), link.uri().to_owned())),
        }
    }

    /// Writes what changes from this pen to `next`, and takes it up.
    fn take(&mut self, out: &mut String, next: Self) {
        if next.link != self.link {
            match &next.link {
                Some((id, uri)) => {
                    let _ = write!(out, "\x1b]8;id={id};{uri}\x1b\\");
                }
                None => out.push_str("\x1b]8;;\x1b\\"),
            }
        }
        let style = |pen: &Self| (pen.fg, pen.bg, pen.flags, pen.underline);
        if style(&next) != style(self) {
            out.push_str("\x1b[0");
            let flags = next.flags.unwrap_or(Flags::empty());
            for (flag, code) in [
                (Flags::BOLD, "1"),
                (Flags::DIM, "2"),
                (Flags::ITALIC, "3"),
                (Flags::UNDERLINE, "4"),
                (Flags::DOUBLE_UNDERLINE, "4:2"),
                (Flags::UNDERCURL, "4:3"),
                (Flags::DOTTED_UNDERLINE, "4:4"),
                (Flags::DASHED_UNDERLINE, "4:5"),
                (Flags::INVERSE, "7"),
                (Flags::HIDDEN, "8"),
                (Flags::STRIKEOUT, "9"),
            ] {
                if flags.contains(flag) {
                    out.push(';');
                    out.push_str(code);
                }
            }
            if let Some(color) = next.fg {
                color_code(out, color, 30, 90, "38");
            }
            if let Some(color) = next.bg {
                color_code(out, color, 40, 100, "48");
            }
            if let Some(color) = next.underline {
                color_code(out, color, 0, 0, "58");
            }
            out.push('m');
        }
        *self = next;
    }
}

/// One colour as SGR parameters: the 16 named ones by their own codes (`base`, `bright`), the
/// rest from the 256 or as RGB. Underline colours have no named codes.
fn color_code(out: &mut String, color: Color, base: u8, bright: u8, extended: &str) {
    match color {
        Color::Named(named) => {
            let index = named as usize;
            match u8::try_from(index) {
                Ok(index) if index < 8 && base != 0 => {
                    let _ = write!(out, ";{}", base + index);
                }
                Ok(index) if index < 16 && base != 0 => {
                    let _ = write!(out, ";{}", bright + index - 8);
                }
                Ok(index) if index < 16 => {
                    let _ = write!(out, ";{extended}:5:{index}");
                }
                // The default colours and the dim ones the engine names itself: nothing to set.
                _ => {}
            }
        }
        Color::Indexed(index) => {
            let _ = write!(out, ";{extended}:5:{index}");
        }
        Color::Spec(rgb) => {
            let _ = write!(out, ";{extended}:2::{}:{}:{}", rgb.r, rgb.g, rgb.b);
        }
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::terminal::GridSize;

    fn term(size: GridSize, bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &size, VoidListener);
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut term, bytes);
        term
    }

    /// Draws `bytes` in one terminal, replays it into another and checks they hold the same.
    fn round_trip(size: GridSize, bytes: &[u8]) {
        let original = term(size, bytes);
        let copy = term(size, &replay(&original));
        assert_eq!(copy.history_size(), original.history_size(), "scrollback length");
        let first = if original.mode().contains(TermMode::ALT_SCREEN) { Line(0) } else { original.topmost_line() };
        for line in first.0..=original.bottommost_line().0 {
            for column in 0..original.columns() {
                let point = alacritty_terminal::index::Point::new(Line(line), Column(column));
                let (want, got) = (&original.grid()[point], &copy.grid()[point]);
                let look = |cell: &Cell| {
                    (
                        cell.c,
                        cell.fg,
                        cell.bg,
                        cell.flags,
                        cell.zerowidth().map(<[char]>::to_vec),
                        cell.underline_color(),
                        cell.hyperlink().map(|link| link.uri().to_owned()),
                    )
                };
                assert_eq!(look(got), look(want), "cell at line {line}, column {column}");
            }
        }
        assert_eq!(copy.grid().cursor.point, original.grid().cursor.point, "cursor");
        assert_eq!(copy.grid().cursor.template, original.grid().cursor.template, "pen at the cursor");
        assert_eq!(*copy.mode(), *original.mode(), "modes");
        assert_eq!(copy.cursor_style(), original.cursor_style(), "cursor style");
    }

    /// `count` lines, each `prefix` and its number.
    fn numbered(prefix: &str, count: usize) -> String {
        (0..count).fold(String::new(), |mut lines, n| {
            let _ = write!(lines, "{prefix} {n}\r\n");
            lines
        })
    }

    const SMALL: GridSize = GridSize { cols: 20, rows: 5 };

    #[test]
    fn rebuilds_plain_text_and_the_cursor() {
        round_trip(SMALL, b"hello\r\nworld");
        round_trip(SMALL, b"");
        round_trip(SMALL, b"\x1b[3;7Hhere");
    }

    #[test]
    fn rebuilds_scrollback() {
        let lines = numbered("line", 40);
        round_trip(SMALL, lines.as_bytes());
    }

    #[test]
    fn keeps_only_the_last_of_a_long_scrollback_when_asked() {
        let original = term(SMALL, numbered("line", 40).as_bytes());
        let copy = term(SMALL, &replay_with_history(&original, 10));
        assert_eq!(copy.history_size(), 10);
        // The screen and the ten lines above it are the same; what's older isn't there.
        for line in -10..=original.bottommost_line().0 {
            for column in 0..original.columns() {
                let point = alacritty_terminal::index::Point::new(Line(line), Column(column));
                assert_eq!(copy.grid()[point].c, original.grid()[point].c, "line {line}");
            }
        }
        assert_eq!(copy.grid().cursor.point, original.grid().cursor.point);
    }

    #[test]
    fn rebuilds_rows_that_wrapped() {
        round_trip(SMALL, b"a line far longer than twenty columns, wrapping twice\r\nnext");
        // Exactly full: the next character wraps, a line break doesn't.
        round_trip(SMALL, b"abcdefghijklmnopqrst\r\nu");
    }

    #[test]
    fn rebuilds_colours_and_styles() {
        round_trip(
            SMALL,
            b"\x1b[1;31mred\x1b[0m \x1b[3;4:3;38;2;10;20;30mrgb\x1b[0m \x1b[48;5;200mbg\x1b[0m\r\n\x1b[7;9;2minv\x1b[58:5:3;4mul\x1b[0m\r\n\x1b[44m   \x1b[0m\r\n\x1b[92;101mbright",
        );
    }

    #[test]
    fn keeps_the_pen_the_program_left_on() {
        round_trip(SMALL, b"plain \x1b[1;32mstill green");
    }

    #[test]
    fn rebuilds_wide_characters_and_accents() {
        round_trip(SMALL, "日本語 ok 🪐\r\ne\u{301} combined\r\n1234567890123456789日".as_bytes());
    }

    #[test]
    fn rebuilds_links() {
        round_trip(SMALL, b"see \x1b]8;id=a;https://acme.dev/docs\x1b\\the docs\x1b]8;;\x1b\\ now");
    }

    #[test]
    fn rebuilds_modes_and_the_cursor_shape() {
        round_trip(SMALL, b"\x1b[?1h\x1b=\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?25l\x1b[5 q\x1b[>1u");
        round_trip(SMALL, b"\x1b[?7l\x1b[4h\x1b[?1007l");
    }

    #[test]
    fn rebuilds_a_full_screen_program() {
        let lines = numbered("shell", 10);
        round_trip(SMALL, format!("{lines}\x1b[?1049h\x1b[H\x1b[2Jvim-ish\x1b[5;1H\x1b[7m-- INSERT --").as_bytes());
    }

    #[test]
    fn rebuilds_a_claude_code_like_screen() {
        let size = GridSize { cols: 60, rows: 12 };
        let mut bytes = Vec::new();
        for n in 0..30 {
            bytes.extend(
                format!(
                    "\x1b[38;2;215;119;87m●\x1b[0m \x1b[1mUpdate\x1b[0m(src/file{n}.ts)\r\n  ⎿  Updated with \x1b[1m{n}\x1b[0m additions\r\n"
                )
                .bytes(),
            );
        }
        bytes.extend(
            "\x1b[48;2;220;240;220m 43 + {canPay && (                                          \x1b[0m\r\n".bytes(),
        );
        bytes.extend("╭──────────────────────────────────────────────────────────╮\r\n│ > \x1b[7m \x1b[0m                                                      │\r\n╰──────────────────────────────────────────────────────────╯\r\n  \x1b[38;5;135m⏵⏵ accept edits on\x1b[0m".bytes());
        bytes.extend(b"\x1b[?2004h\x1b[?1004h\x1b[?25l");
        round_trip(size, &bytes);
    }
}
