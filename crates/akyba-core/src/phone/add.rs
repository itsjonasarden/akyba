//! Adding this Mac on a phone without typing: the link Settings → Devices shows as a QR code, which
//! the iPhone's camera (or Akyba's own scanner) opens, and the QR code's squares to draw.

use std::fmt::Write as _;

/// The link a phone opens to add this Mac: where to reach it on the tailnet, what to call it, and
/// the pairing code that lets it in without anyone clicking Allow.
/// `akyba://add?host=akyba-studio.acme.ts.net&port=7377&name=Sam%27s%20MacBook&code=…`
pub fn link(host: &str, port: u16, mac: &str, code: &str) -> String {
    format!(
        "akyba://add?host={}&port={port}&name={}&code={}",
        encode(host.trim_end_matches('.')),
        encode(mac),
        encode(code)
    )
}

/// Percent-encodes everything but the characters a URL never needs escaped (RFC 3986's unreserved).
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A QR code's squares, row by row, `true` where it's dark; without its quiet zone, which whoever
/// draws it leaves around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Squares {
    /// How many squares across, and down.
    pub width: usize,
    pub dark: Vec<bool>,
}

impl Squares {
    /// The QR code for `text`, with medium error correction, which a phone's camera reads easily
    /// off a screen. None if the text is too long for any QR code.
    pub fn of(text: &str) -> Option<Self> {
        let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
        let width = code.width();
        let dark = code.to_colors().into_iter().map(|color| color == qrcode::Color::Dark).collect();
        Some(Self { width, dark })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.dark.get(y * self.width + x).copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_names_the_mac_where_the_phone_reaches_it() {
        assert_eq!(
            link("akyba-sams-macbook.acme.ts.net.", 7377, "Sam's MacBook", "ABCDEFGHIJKLMNOP"),
            "akyba://add?host=akyba-sams-macbook.acme.ts.net&port=7377&name=Sam%27s%20MacBook&code=ABCDEFGHIJKLMNOP"
        );
        assert_eq!(encode("Café & co"), "Caf%C3%A9%20%26%20co");
    }

    #[test]
    fn a_link_becomes_a_square_qr_code_with_its_finders() {
        let squares = Squares::of(&link("akyba-sams-macbook.acme.ts.net", 7377, "Sam's MacBook", "ABCDEFGHIJKLMNOP"))
            .expect("fits");
        assert_eq!(squares.dark.len(), squares.width * squares.width);
        assert!(squares.width >= 21 && (squares.width - 21).is_multiple_of(4), "a QR code's size");
        // The finder pattern's corner squares are dark in three corners.
        let last = squares.width - 1;
        assert!(squares.is_dark(0, 0) && squares.is_dark(last, 0) && squares.is_dark(0, last));
        assert!(!squares.is_dark(7, 7), "the separator around a finder is light");
    }
}
