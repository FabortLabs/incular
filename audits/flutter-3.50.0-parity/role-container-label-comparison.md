# Raw button semantic labels

The authored pinned probe `role_container_label_test.dart` compares
a raw `Semantics(container: true, button: true, onTap: ...)`, not a
themed or built-in button. Its visible text is part of the same
semantic node and changes from “Save draft” to “Save changes” without
changing the button's semantic identity. The tap action still invokes
the callback. Setting explicit child nodes keeps the same tappable
button and moves the text label into a separate, non-tappable child.

Previously the retained button node had no label even with compatible
text beneath it. Now the raw button container merges compatible labels
and receives descendant content invalidations. The mounted native
regression also checks AccessKit's actual Button, label and Click
projection. The authored comparison does not increase the count of
paired upstream registrations.
