# A portal inside a shrink-wrapped manual Overlay

The unchanged :626 original and the native mounted control both succeed:
an eligible sizing entry with a 40×40 anchor gives its unbounded Overlay
an actual retained size of 40×40, even while its portal is open.

The eight Flutter controls generated at :668 cover bounded and unbounded
hosts, ordinary and layout-built portals, and tight and loose anchor
constraints. They check opening, resizing from 100×100 to 200×200,
hiding and reopening without changing the 40×40 anchor. The native
control reproduces a real gap: the 100×100 host is correctly sized, but
its ordinary popup is 0×0 at the anchor's lower edge instead of filling
the host. Run the ignored focused test to reproduce this. No pairing
credit is recorded for :668 yet.
