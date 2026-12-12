# Open ListView refreshes inherited text style on rebuild

The pinned `widgets/list_view_with_inherited_test.dart:35` and the
native reproduction both passed. Deleting “three” from the source
removes its widget. The remaining keys keep their new order, with
“four” moving to y=200. The actual text draw commands for all the
remaining rows use font size 6 instead of the earlier 7, exercising
inherited style rather than just checking whether a key exists.
Empty rows continue below the last labeled item, with no declared
item count.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_inherited_builder -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_with_inherited_test.dart \
  'ListView is a build function (smoketest)'
```
