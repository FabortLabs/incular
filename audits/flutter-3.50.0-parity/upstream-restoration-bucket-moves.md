# Flutter restoration bucket moves and disposal

All 13 original cases below passed on the pinned Flutter reference.
The Rust controls start with the same raw data, move real writable
bucket handles, and check the binary save and scheduling state.
The two existing no-op dispositions now also have direct binary-bucket
evidence; they do not add to the pair count.

| Pinned `services/restoration_bucket_test.dart` | Comparison |
| --- | --- |
| :325, :619 | Disposing a claim prunes its saved subtree and the final child map; all ten operations reject the disposed handle and its aliases. |
| :357, :372 | A same-ID rename does not schedule data. Moving to a free ID preserves the node, owner, and values; the old raw key disappears. |
| :394, :412 | An occupied rename changes the incoming handle's ID immediately but delays publication. At flush a surviving incumbent produces an error; disposing it in the same frame publishes the incoming data. |
| :442 | Renaming a staged child leaves the original incumbent's raw data alone and publishes the staged bucket at its new address. |
| :466, :478, :505 | Same-parent adoption is a no-op. Adopting a detached child schedules data, and reparenting preserves data while pruning the old empty child map. |
| :537, :551 | Adoption at a claimed address uses the same deferred conflict and same-frame release rules as rename. |
| :579 | Moving a pending child to an occupied address leaves the source incumbent intact and updates only the correct destination after release. |

The native API returns typed errors for Flutter's debug-only integrity
checks. It also rejects cycles, nested placement of the session root,
cross-session moves, and overwriting unclaimed stored data atomically.
Cross-manager moves are not claimed. Another supplemental control verifies
that detached data is not published until adopted. Nineteen focused bucket
checks plus all seven root-channel checks passed.
