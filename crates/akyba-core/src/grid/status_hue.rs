//! A tracker's own status colour (ClickUp's "#5f55ee") drawn in Akyba's palette instead: the
//! nearest of its state colours by hue, or a neutral grey for a colour with little of one. So each
//! appearance has one set of colours, whatever the tracker picked.

/// One of Akyba's colours a status can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    Blue,
    Orange,
    Green,
    Red,
    Neutral,
}

/// The nearest of Akyba's colours to `hex` (`#rrggbb`); `None` for something that isn't one.
#[must_use]
pub fn of(hex: &str) -> Option<Hue> {
    let value = u32::from_str_radix(hex.trim().trim_start_matches('#'), 16)
        .ok()
        .filter(|_| hex.trim().trim_start_matches('#').len() == 6)?;
    let [r, g, b] = [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff].map(|channel| f64::from(channel) / 255.);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let chroma = most - least;
    // Greys, near-whites and near-blacks read as no colour at all.
    if chroma < 0.2 || most < 0.2 {
        return Some(Hue::Neutral);
    }
    let hue = if (most - r).abs() < f64::EPSILON {
        60. * ((g - b) / chroma).rem_euclid(6.)
    } else if (most - g).abs() < f64::EPSILON {
        60. * ((b - r) / chroma + 2.)
    } else {
        60. * ((r - g) / chroma + 4.)
    };
    Some(match hue {
        h if !(15. ..345.).contains(&h) => Hue::Red,
        h if h < 70. => Hue::Orange,
        h if h < 170. => Hue::Green,
        h if h < 290. => Hue::Blue,
        _ => Hue::Red,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trackers_colours_land_on_akybas() {
        // ClickUp's defaults: in progress purple, review yellow, to do grey, done green.
        assert_eq!(of("#5f55ee"), Some(Hue::Blue));
        assert_eq!(of("#f8ae00"), Some(Hue::Orange));
        assert_eq!(of("#87909e"), Some(Hue::Neutral));
        assert_eq!(of("#008844"), Some(Hue::Green));
        assert_eq!(of("#e50000"), Some(Hue::Red));
        assert_eq!(of("#ee5e99"), Some(Hue::Red));
        assert_eq!(of("#0f9d9f"), Some(Hue::Blue));
    }

    #[test]
    fn what_isnt_a_colour_is_nothing() {
        assert_eq!(of("purple"), None);
        assert_eq!(of("#abc"), None);
    }
}
