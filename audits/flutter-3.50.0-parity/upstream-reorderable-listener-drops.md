# Reorderable hit testing, listener enablement, and fixed-row drops

Five unchanged cases passed in the pinned `widgets/reorderable_list_test.dart`
(:333, :1484, :1530, :1579, :1626). The native `reorderable` test binary passed.

- **:333, fixed-height sliver:** An 800×600 viewport contains eight 100-pixel
  rows. Exactly the first six text labels are hit-testable; the other two
  may be cached without being hit. The diagonal 12×60 movement from
  (12, 50) leaves the list in place. Four real drags along the labels
  (+51, -51, +151, -200 pixels) reproduce the Flutter order and exact
  row origins after each drop. Native also checks the origins of cached rows.
- **:1484–:1626, listener enablement:** For both immediate and delayed
  listeners, five 100-pixel rows receive the same 50-pixel drag from the
  first label's center. The immediate-enabled case waits 100 ms; the
  disabled cases and the delayed listener wait 500 ms. A live callback
  updates the data order. Enabled listeners report exactly one (0, 1)
  callback and move the first label to y=100. Disabled listeners report
  none and keep both the data and rendered positions unchanged.

The independent native keyed-listener regression checks that attaching a key
to the listener itself does not make it inert or lose its mounted identity.
