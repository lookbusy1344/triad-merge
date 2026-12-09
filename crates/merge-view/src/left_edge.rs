//! The sticky left edge (spec §5, Long lines): text at its left edge stays there until a wheel
//! or trackpad move is clearly sideways, so the drift of a vertical scroll does not shift it.

/// The sideways travel, in pixels, that takes text off its left edge.
pub const BREAK_AWAY: f32 = 12.0;

/// How many times its vertical travel a move's sideways travel must be to leave the edge.
pub const SIDEWAYS_RATIO: f32 = 2.0;

/// One pane's hold on its left edge: the travel since the move last turned sideways.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LeftEdge {
    right: f32,
    down: f32,
}

impl LeftEdge {
    /// Fingers touched the trackpad: earlier travel no longer counts.
    pub fn begin(&mut self) {
        *self = Self::default();
    }

    /// The part of a move of `right` and `down` pixels that scrolls text standing `left`
    /// pixels from its left edge to the right: all of `right`, or 0 while the edge holds it.
    pub fn travel(&mut self, left: f32, right: f32, down: f32) -> f32 {
        if left > 0.0 {
            self.begin();
            return right;
        }
        self.right += right;
        self.down += down;
        if self.right <= self.down.abs() {
            self.begin();
            return 0.0;
        }
        let sideways = self.right >= self.down.abs() * SIDEWAYS_RATIO;
        if sideways && self.right >= BREAK_AWAY { right } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What each of `moves`, right and down, scrolls text that starts at the left edge.
    fn scrolled<const N: usize>(edge: &mut LeftEdge, moves: [(f32, f32); N]) -> [f32; N] {
        let mut left = 0.0;
        moves.map(|(right, down)| {
            let used = edge.travel(left, right, down);
            left += used;
            used
        })
    }

    #[test]
    fn the_drift_of_a_vertical_scroll_never_adds_up() {
        assert_eq!(scrolled(&mut LeftEdge::default(), [(5.0, 20.0); 10]), [0.0; 10]);
    }

    #[test]
    fn a_stray_sideways_packet_in_a_vertical_scroll_is_held() {
        let moves = [(1.0, 20.0), (8.0, 0.0), (1.0, 20.0), (8.0, 0.0)];
        assert_eq!(scrolled(&mut LeftEdge::default(), moves), [0.0; 4]);
    }

    #[test]
    fn a_sideways_swipe_leaves_the_edge_at_the_break_away_distance() {
        // 5 + 5 falls short of 12; the third packet passes it, and the fourth is free.
        let moves = [(5.0, 0.0), (5.0, 0.0), (5.0, 0.0), (1.0, 0.0)];
        assert_eq!(scrolled(&mut LeftEdge::default(), moves), [0.0, 0.0, 5.0, 1.0]);
        assert_eq!(scrolled(&mut LeftEdge::default(), [(12.0, 0.0)]), [12.0]);
        assert_eq!(scrolled(&mut LeftEdge::default(), [(11.9, 0.0)]), [0.0]);
    }

    #[test]
    fn a_diagonal_move_leaves_the_edge_only_when_twice_as_far_sideways() {
        assert_eq!(scrolled(&mut LeftEdge::default(), [(40.0, 20.0)]), [40.0]);
        assert_eq!(scrolled(&mut LeftEdge::default(), [(40.0, 21.0)]), [0.0]);
        // Up counts as down does.
        assert_eq!(scrolled(&mut LeftEdge::default(), [(40.0, -21.0)]), [0.0]);
    }

    #[test]
    fn a_vertical_scroll_that_turns_sideways_leaves_the_edge() {
        let moves = [(0.0, 500.0), (10.0, 1.0), (10.0, 1.0)];
        assert_eq!(scrolled(&mut LeftEdge::default(), moves), [0.0, 0.0, 10.0]);
    }

    #[test]
    fn text_off_the_edge_scrolls_freely() {
        let mut edge = LeftEdge::default();
        assert_eq!(edge.travel(1.0, 3.0, 50.0), 3.0);
        assert_eq!(edge.travel(1.0, -3.0, 50.0), -3.0);
    }

    #[test]
    fn text_back_at_the_edge_sticks_again() {
        let mut edge = LeftEdge::default();
        assert_eq!(
            scrolled(&mut edge, [(40.0, 0.0), (-40.0, 0.0), (5.0, 0.0)]),
            [40.0, -40.0, 0.0]
        );
    }

    #[test]
    fn a_swipe_past_the_edge_is_not_owed_back() {
        let moves = [(-500.0, 0.0), (12.0, 0.0)];
        assert_eq!(scrolled(&mut LeftEdge::default(), moves)[1], 12.0);
    }

    #[test]
    fn a_new_gesture_starts_from_nothing() {
        let mut edge = LeftEdge::default();
        assert_eq!(edge.travel(0.0, 8.0, 0.0), 0.0);
        edge.begin();
        assert_eq!(edge.travel(0.0, 8.0, 0.0), 0.0);
        assert_eq!(edge.travel(0.0, 8.0, 0.0), 8.0);
    }
}
