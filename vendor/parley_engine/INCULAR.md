# Incular patch

This is `parley_engine` 0.12.0 from crates.io, archive SHA-256
`b74c0d373e462e504ad4436710a39f099e18e848e1ee711f70cd2dcd5a69b290`.
The upstream dual-license texts are retained.

The only source change is the classification in `shape/cluster.rs`
that routes Flutter's breakable Unicode space separators through
Parley's hanging-space layout branch. The source text, glyphs,
advances, break opportunities, and word-spacing classes are unchanged.
The three non-breaking spaces do not enter that branch. Revisit the
patch when upgrading Parley or when its layout exposes an appropriate
separator policy.
