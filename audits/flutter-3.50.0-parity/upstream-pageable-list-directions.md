# PageView default and horizontal drag directions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/pageable_list_test.dart`.

All five unchanged Flutter cases passed. Incular lays out the centered
empty default PageView with no mounted pages. For the other four cases it
mounts six labeled pages in a centered 600 × 300 viewport within an
800 × 600 frame, then dispatches actual touch packets with a 600-pixel
horizontal movement and pumps the resulting scroll simulation.

| Original | Direction | Reverse | Gesture that advances |
| --- | --- | --- | --- |
| :71 | LTR | No | Left |
| :99 | LTR | Yes | Right |
| :133 | RTL | No | Right |
| :167 | RTL | Yes | Left |

Each fixture starts without an `on_page_changed` event, advances from
page 0 to page 1, then returns to page 0. The callback sequence is exactly
`[1, 0]`, including after another gesture toward the start edge. After
each settled gesture the current page alone is mounted, and its
layout bounds match the viewport. The edge case does not keep a second
page alive or emit a duplicate callback.

Run the native matrix with `--test flutter350_upstream_page_gestures
pageable_list`; both focused fixture tests passed.
