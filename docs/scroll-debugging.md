# Trackpad scroll problems

This file tells where to look when a scroll in a pane is not correct. The scroll can be slow, sticky or jerky. It can stop too early, or move the panes out of step. It also tells how to make the problem occur again in a test.

## The two scroll paths

The result pane and the diff panes are `gpui-base` editors with scroll bounce. Scroll bounce is on by default on macOS. A wheel event over one of these panes goes through `InputBaseState::on_scroll_wheel` (`vendor/gpui-base/src/input/base/state.rs`) and `Overscroll::packet` (`vendor/gpui-base/src/overscroll.rs`). The editor claims the event in the capture phase through `scroll_bounce::claim_scroll`.

The top panes of the merge window are a plain GPUI `uniform_list` without scroll bounce. GPUI hit-tests a wheel event at the pointer, so the list gets only the wheel events over itself.

If a symptom occurs only in the editors, examine the wheel path of the editor. If it occurs in all panes, examine the scroll sync: `sync_scroll` in `crates/merge-app/src/window/scrolling.rs` and `diff_window.rs`.

## What macOS sends

The macOS backend of GPUI (`gpui_platform_macos/src/events.rs`) maps the trackpad phases:

| NSEvent phase | `TouchPhase` |
|---|---|
| `MayBegin`, `Began` | `Started` |
| `Ended` | `Ended` |
| all other phases, momentum included | `Moved` |

Deltas are fractional `ScrollDelta::Pixels`. `TestWindowExt::scroll` sends only `Moved` packets of whole pixels, so it does not find the failures below. It also draws a frame before and after each packet. This hides a pane that follows one frame late.

## Overscroll state

`Overscroll::packet` tells a closure to scroll the text by `dy` and to return the part that it used. The part that it did not use stretches the edge. While an edge is stretched, `Physics::pull` takes all packets until the motion goes back past the edge. `Physics::begin` keeps an edge that returns where it is. Thus a gesture that starts before the edge comes to rest takes hold of it.

This state lasts for one gesture: `Physics::dragging`, the stretch `position`, and `Overscroll::spent`. If a symptom lasts one gesture and stops when the fingers lift, examine this state.

## Failures and their tests

| Symptom | Cause | Tests |
|---|---|---|
| A gesture stops after some packets and scrolls about half a line over the whole trackpad | The closure reports a used amount that a rounding error makes smaller than `dy`. This starts a stretch in the middle of the text. Each closure returns `dy` unless the offset was clamped. | `one_trackpad_gesture_scrolls_the_result_by_every_packet` (merge-app), `test_scroll_bounce_keeps_a_gesture_scrolling_through_rounding` (editor), `a_gesture_keeps_scrolling_through_rounding` (`ScrollBounce`) |
| The start of each scroll is slow | A finger that lifts while it moves in the middle of the text throws the edge. The next gesture pulls it. The edge gets a speed at release only when it is stretched. | `lifting_a_moving_finger_inside_the_text_leaves_the_edge_at_rest` (overscroll), `test_scroll_bounce_starts_the_next_gesture_scrolling` (editor), `the_gesture_after_a_lift_scrolls_the_result_from_its_first_packet` (merge-app) |
| Diff window, wheel without wrap: the other pane follows sideways in jerks. A swipe back to the left edge can leave it scrolled to the right | An editor applies a scroll offset only at layout. Until then, it reports its old offset. Two `set_scroll_offset` calls in one frame, one for each axis, each fill the other axis from the old offset. Thus the second call cancels the first. A sideways swipe also moves down a small distance, so the vertical sync removed the sideways move. Each write goes through `DiffWindow::scroll_pane` into a `ScrollTarget`. `apply_target` gives each pane both axes in one call (`DESIGN.md` §A6.3). | `a_diagonal_scroll_moves_the_other_pane_both_ways` (merge-app) |
| A vertical scroll moves the text sideways, away from the left edge | A trackpad packet includes the sideways drift of the fingers, and an editor applies both parts of it. `merge_view::left_edge::LeftEdge` holds the edge until the move is clearly sideways (`DESIGN.md` §A6.3). | `a_vertical_scroll_that_drifts_leaves_the_panes_at_the_left_edge`, `a_vertical_scroll_that_drifts_leaves_the_diff_panes_at_the_left_edge` (merge-app), `left_edge` (merge-view) |
| The wheel cannot get to the end of a pane | Scroll sync copies the clamped top of a follower back to the pane that moved. `merge_view::scroll::ScrollSync` records the pane that the last sync moved. The next sync accepts its top as synced. | `wheel_over_the_result_scrolls_it_to_its_end`, `wheel_over_the_rows_scrolls_them_past_the_end_of_the_result` (merge-app), `a_follower_held_at_its_end_does_not_pull_the_leader_back` (merge-view) |

### Signatures

Each item tells how a failure shows in a probe. Use it to tell a known failure from a new bug.

- **Rounding.** A gesture of 1.37 px packets over the result: the text moves for 5 packets, then stops for the other 1495. Print `rest`, `used` and `unused` for each packet in `Overscroll::packet`. The packet where it stops shows `unused 1.19e-7`: `after - before` of two f32 tops was smaller than `dy`. When the fingers lift, the problem stops.
- **Throw at lift.** Swipe, lift while the fingers move, step the clock and print the stretch at each frame. After a lift in the middle of the text, the stretch increases from 0 to about −2.85 px. This is the throw. In the next gesture, the top does not move while the stretch increases.
- **Clamp sent back.** A wheel sweep to the end of the result stops too early. In the fixture that found it, the sweep stops at 2608 px of 2834.5 px. In a merge that deletes the second half of the file, the wheel cannot scroll the rows through the deleted lines. The scrollbar still gets to the end.
- **Axis cancelled.** One wheel packet over a diff pane has a sideways part and a vertical part. The other pane takes the top and keeps its old left offset: (0, 150), where the pane scrolled to (40, 150). Packets that are only sideways sync. Thus `TestWindowExt::scroll` with only an x delta passes.

### Causes that are not possible

- Wheel events that go to the wrong pane. GPUI hit-tests at the pointer, and the editor claims the event in the capture phase.
- The frame cost to render the rows again at each sync. That cost makes all frames slow, not one gesture. The scrollbar path also has that cost.

### Ranges

The ranges of the panes are different:

- The result scrolls half a viewport past its last line (`scroll_beyond_last_line`).
- The viewports have different heights.
- A region can hold more lines in one pane than in a different pane.

A follower that gets a top past its end clamps it in its next prepaint.

The scrollbar sets an absolute offset at each mouse move. Thus it hides a bug that cancels or loses a wheel delta. A scrollbar that operates correctly does not prove much.

## Method

1. Ask when the problem occurs: during a drag, at the start of a gesture, or during momentum. Each answer points to a different branch of `Overscroll::packet`. Ask if the problem stops when the fingers lift. If it does, the cause is state that lasts one gesture.
2. Make the problem occur in a headless test. Use events in the shape that the platform sends:
   - touch phases
   - fractional deltas
   - the clock advanced between packets (`cx.executor().advance_clock`)
   - a frame drawn after each packet

   Send them with `window.dispatch_event` at the centre of the pane, as `trackpad` in `crates/merge-app/tests/scroll.rs` does.
3. Assert the movement of each packet, not only the end state. A sweep that checks each step shows where the response changes. Calculate the expected ends from line counts and viewport heights.
4. When a test shows the problem, print the physics state for each packet (`rest`, `used`, `unused`). Find the first wrong value. Remove the prints before you commit.
5. Find all other writes to the same editor in the frame. A second `set_scroll_offset` before the pane does its layout cancels the other axis of the first. In the diff window, write through `scroll_pane`, never through `set_scroll_offset`.
6. If the bug is in the scroll path of the editor, fix it in the vendored crate. Mark the change with a `triad:` comment. List it in `vendor/gpui-base/PATCHES.md`. Describe the problem in `docs/gpui-kit-issues.md`.

## Cases that no test covers

- Momentum packets after a lift, and a gesture that starts during momentum.
- A slow drag that stops before the fingers lift. It throws nothing.
- Mouse wheels and other devices that send precise deltas without phases.
