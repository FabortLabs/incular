# Frame recheck: jump clamp and painted row colors

The pinned Flutter and Incular frame harnesses were rerun at 800×600,
with an in-range jump to 125 and an attached jump to 100,000. The latter
remains at 100,000 on the first frame before the spring returns toward
the maximum (1,400).

All six offsets were equal after rounding each Flutter observation to
the nearest binary32 value, which is the return type of Incular's
`ScrollController::offset`. In particular:

| Time | Raw Flutter | Incular and nearest binary32 Flutter |
| --- | ---: | ---: |
| 64 ms | 97856.20106027898 | 97856.203125 |
| 80 ms | 92679.30458677986 | 92679.3046875 |

The raw traces are still written unmodified. The fixture declares only
the offset's native binary32 precision. Comparison demands equality
with the single nearest value and rejects either adjacent float; it
does not increase the global tolerance. The report preserves the
largest raw difference (0.002064721019). Binary64 numerical identity
at this magnitude is not claimed.

The fresh baseline also showed missing colors for the two probed rows.
The Incular recorder was overlooking the dedicated ColoredBox render
kind. It now recognizes that fill, and both row colors match on all
frames where the rows are present. The neighboring notification (3
frames) and retarget (24 frames) comparisons also passed unchanged.
