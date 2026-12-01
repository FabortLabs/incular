# EditableText configuration and zero geometry

The pinned obscured multiline and zero-area originals pair. A one-line
obscured field mounts normally. The final Rust descriptor rejects a
bounded or unbounded multiline obscured field with a typed configuration
error, both at mount and when updating an existing field. This happens
before changing the old tree. A valid unobscured multiline replacement
still works. The Flutter debug constructor asserts on the same invalid
configuration; Rust validates the assembled builder instead.

A mounted raw editor at size zero accepts a new collapsed controller
selection without turning into a nonzero field or throwing in layout
or paint. The initial audit used a singular affine scale as a control for
the separate zero-matrix caret case.

## Exact zero homogeneous plane

Pinned `editable_text_test.dart:10104` now pairs using the actual 4×4
zero matrix. A transform with an everywhere-zero homogeneous denominator
has no paintable or hittable area, but it still lays out the child.
Before painting, the mounted editor returns finite local caret bounds at
position zero. The retained matrix query still reports the exact zero
matrix, not a fabricated finite affine coordinate map.

The original pinned caret test and 31 Incular editable and transform tests
passed. Real variable-denominator perspective remains unsupported by this
affine constructor; the existing rejection test still passes.
