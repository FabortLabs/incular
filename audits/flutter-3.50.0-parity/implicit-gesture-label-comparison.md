# Ordinary labels and mounted gesture actions

The authored pinned `implicit_gesture_label_merge_test.dart` checks
a plain labelled semantic container around a real GestureDetector.
Flutter publishes one “Save changes” node with the gesture's tap.
The native baseline split the tap into an unlabeled child, so a
screen reader selecting the labelled container could not invoke it.

The retained collector now treats a raw gesture action as a compatible
fragment when it has no separate focus annotation or conflicting
action. The native test dispatches through the labelled node to the
actual mounted callback. Turning on explicit child nodes, or giving
a second child a competing tap, keeps the actions on their individual
nodes. Removing the conflict restores the combined action without
replacing the labelled node.

The authored comparison adds no paired original registration. The
adjacent raw gesture, explicit exclusion and custom callback tests
passed separately.
