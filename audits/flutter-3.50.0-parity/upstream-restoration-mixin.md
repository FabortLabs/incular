# Mounted restorable property lifecycle

Reference: `packages/flutter/test/widgets/restoration_mixin_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Native behavior verified |
| --- | --- |
| :11, claims bucket | The explicit scope lease prevents a simultaneous duplicate claim. The mounted property initializes to 10, the output lays out at 10 on the first and subsequent frames, and the runtime snapshot stores `foo=10` beneath `hello world 1234`. An instrumented backend confirms one absent read and one default write. |
| :43, claimed bucket with data | An explicitly supplied, prepopulated scope restores `foo=22` before the first displayed frame. The retained child builds once at 22 and the backend confirms one read without reserializing the value. |

The native lifecycle uses explicit leases, scoped typed `Restorable` values,
and mount-time binding, not a Dart `RestorationMixin` on `State`. The tests
compare mounted and backing-store behavior, not Dart callback names or the
byte format of the persisted Dart map. The two unmodified Flutter originals
and three focused native tests passed.
