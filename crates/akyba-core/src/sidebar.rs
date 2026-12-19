//! How the sidebar shares its height between the sections that grow with what they hold: the
//! groups, the files (or changes) and the pull requests. Each takes what it needs up to its share
//! of the room; what a section leaves of its share goes to the groups and the files that want more,
//! in proportion to their shares, and only then to the pull requests, so nothing stands empty while
//! another section scrolls and the pull requests stay the small section they are.

/// The sidebar's sections that share the room, in its order from the top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sections {
    pub groups: f32,
    pub files: f32,
    pub pull_requests: f32,
}

/// The most of the room each section takes while the others want it too: the groups and the files
/// two fifths each, the pull requests a fifth.
pub const SHARES: Sections = Sections { groups: 0.4, files: 0.4, pull_requests: 0.2 };

/// The heights the sections get out of `room`, given what each `wants` (its whole content;
/// `f32::INFINITY` for a list that fills whatever it's given). Every section gets what it wants
/// when they all fit; otherwise each its share (or all it wants, when that's less), and what's left
/// goes to the groups and files, then to the pull requests.
#[must_use]
pub fn split(room: f32, wants: Sections) -> Sections {
    let room = room.max(0.);
    let wants = [wants.groups, wants.files, wants.pull_requests].map(|want| want.max(0.));
    let shares = [SHARES.groups, SHARES.files, SHARES.pull_requests];
    let mut given: [f32; 3] = std::array::from_fn(|index| wants[index].min(room * shares[index]));
    let mut left = room - given.iter().sum::<f32>();
    // What's left goes round by share among those that still want more, the groups and files
    // first; a section that's then full drops out, so a couple of rounds settle each.
    for tier in [&[0, 1][..], &[2][..]] {
        for _ in 0..=tier.len() {
            let hungry: Vec<usize> = tier.iter().copied().filter(|&index| given[index] < wants[index]).collect();
            let total: f32 = hungry.iter().map(|&index| shares[index]).sum();
            if left <= 0.01 || total <= 0. {
                break;
            }
            let round = left;
            for &index in &hungry {
                let take = (round * shares[index] / total).min(wants[index] - given[index]);
                given[index] += take;
                left -= take;
            }
        }
    }
    Sections { groups: given[0], files: given[1], pull_requests: given[2] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wants(groups: f32, files: f32, pull_requests: f32) -> Sections {
        Sections { groups, files, pull_requests }
    }

    fn close(a: Sections, b: Sections) -> bool {
        (a.groups - b.groups).abs() < 0.01
            && (a.files - b.files).abs() < 0.01
            && (a.pull_requests - b.pull_requests).abs() < 0.01
    }

    #[test]
    fn everything_fits() {
        assert!(close(split(1000., wants(100., 300., 200.)), wants(100., 300., 200.)));
    }

    #[test]
    fn all_want_more_than_there_is() {
        let heights = split(1000., wants(900., f32::INFINITY, 900.));
        assert!(close(heights, wants(400., 400., 200.)));
    }

    #[test]
    fn a_small_section_gives_its_room_to_the_others() {
        // The pull requests need 50 of their 200: the 150 left goes to groups and files half each.
        let heights = split(1000., wants(900., f32::INFINITY, 50.));
        assert!(close(heights, wants(475., 475., 50.)));
        // Few groups: the files take the rest, the pull requests keep their fifth.
        let heights = split(1000., wants(100., f32::INFINITY, 900.));
        assert!(close(heights, wants(100., 700., 200.)));
    }

    #[test]
    fn the_pull_requests_get_more_only_when_the_others_are_full() {
        let heights = split(1000., wants(100., 300., 900.));
        assert!(close(heights, wants(100., 300., 600.)));
    }

    #[test]
    fn the_files_fill_what_nobody_else_wants() {
        let heights = split(1000., wants(100., f32::INFINITY, 0.));
        assert!(close(heights, wants(100., 900., 0.)));
    }

    #[test]
    fn no_room() {
        assert!(close(split(0., wants(100., 100., 100.)), wants(0., 0., 0.)));
    }
}
