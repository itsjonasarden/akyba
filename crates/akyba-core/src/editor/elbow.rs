//! The lines between a diagram's boxes (lineage, the database): drawn at right angles, across from
//! one box's edge to halfway, then up or down, then across to the other's, as a circuit diagram
//! draws its wires. Distances are the diagram's own, before it's zoomed.

/// How far past the boxes a line between two edges on the same side runs before it turns back.
pub const AROUND: f32 = 40.;

/// The points a line from `from` to `to` passes, in order: across to its turn, along it, across
/// again. A line between two left or two right edges (`same_side`) turns `AROUND` past the
/// further of them, so it never runs through either box.
#[must_use]
pub fn elbow(from: (f32, f32), to: (f32, f32), same_side: bool) -> [(f32, f32); 4] {
    let turn = if same_side { from.0.max(to.0) + AROUND } else { f32::midpoint(from.0, to.0) };
    [from, (turn, from.1), (turn, to.1), to]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_turns_halfway_between_its_boxes() {
        assert_eq!(elbow((100., 10.), (200., 50.), false), [(100., 10.), (150., 10.), (150., 50.), (200., 50.)]);
    }

    #[test]
    fn a_line_between_two_right_edges_turns_past_both() {
        assert_eq!(elbow((300., 10.), (260., 50.), true), [(300., 10.), (340., 10.), (340., 50.), (260., 50.)]);
    }
}
