# Paint-only proxies keep their child's layout measurements

Pinned Flutter 3.50.0, `ab2912035e160d9cad6306df307576da6128ebdb`.

`RenderShaderMask`, `RenderFractionalTranslation`, `RenderAnnotatedRegion`,
`RenderLeaderLayer`, and `RenderFollowerLayer` inherit the measurement
contract of `RenderProxyBox`. The authored pinned test uses a real paragraph
and reads its four intrinsic dimensions, dry size, and dry baseline.
A mounted parent reads the actual baseline during layout, with and without
the wrapper. All five preserve the child measurements, even for an unlinked
follower configured not to paint and a fractional translation that moves
painting vertically.

Before the fix, the native mask returned no value for any of the four
intrinsic queries and lost a real baseline in both dry and live layout.
The five wrappers now forward measurement without laying out an
unlaid child or resolving the mask shader. Live layout retains both child
baseline policies at zero layout offset. Render-time transforms, mask
coverage, and link visibility remain separate from the layout coordinates.
Five pinned probes and eleven focused native tests passed. The native
checks compare each wrapper against its mounted paragraph and guard
against an eager mask callback. A nested retained control separately
verifies that a distinct ideographic baseline can be removed and restored
without collapsing it to the alphabetic value. These authored tests add
no credit to the original registration tally.
