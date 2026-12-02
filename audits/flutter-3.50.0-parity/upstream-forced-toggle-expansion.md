# Expansion and toggle state in forced semantics merges

Pinned Flutter combines both flags in `SemanticsFlags.merge`: true wins
over false, and a single explicit false is not treated as unspecified.
The authored reference probes use a plain labeled control and a stable
MergeSemantics wrapper whose label and state are on separate descendants.
Both pass, including conflicting flags in either child order.

Incular's direct control passed before the change. The merged control
lost both flags entirely, although it kept the label. The forced merge
now collects each optional flag independently and preserves the same
retained and AccessKit node IDs as values go false, true, then absent.
The native probes check the actual AccessKit patch, verify it is not
emitted again on a quiet frame, and require a single node with no
actions or child nodes. This fix does not change implicit merge conflict
rules or coalesce checked and toggled into one framework property.

Both authored Flutter probes and all 11 selected native checks passed,
including the existing checked, selected and direct flag regressions.
These authored probes do not add original-registration credit.
