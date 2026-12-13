# Region selection handles retain the grabbed endpoint

* `widgets/selectable_region_test.dart:4399,4443`: a constrained
  region between plain text siblings still accepts both handles.
  The end moves `6..9` to `6..11`; the start can cross it to `11..9`.
* `widgets/selectable_region_test.dart:4488`: dragging from the third
  paragraph reaches the preceding two, without moving the far end.
* `widgets/selectable_region_test.dart:4542,4589`: either handle can
  cross the other and move back while retaining its original directed
  endpoint and finalizing on release.

The native tests drive pointer input at the actual shaped handle tips.
All five pinned Flutter registrations and 47 focused native tests passed.
