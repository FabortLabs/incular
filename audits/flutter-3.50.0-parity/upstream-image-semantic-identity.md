# A pending image keeps its accessibility identity

Pinned Flutter originals `widgets/image_test.dart:1025,1058` passed.
The native pending image with an explicit 100 × 100 size contributes
one image node, with label `test`, exact bounds and left-to-right
text direction. An excluded image exposes no label or image node,
even after its pixels arrive and it paints.

Previously the visible contents switched from a SizedBox to a
different render object on decode. The authored native control
caught the accessibility node changing its identity even though
its label and geometry stayed the same. The provider now mounts
the same raw image node, with an empty image until decoding finishes.
Semantics identity remains stable and an empty or zero-area image
still emits no paint command. The Flutter originals cover the
pending role and exclusion; identity and continued paint were
independent native regression assertions.
