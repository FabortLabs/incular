import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'SnapshotController suppresses equal changes but always signals clear',
    () {
      final SnapshotController controller = SnapshotController();
      final SnapshotController enabled = SnapshotController(
        allowSnapshotting: true,
      );
      expect(controller.allowSnapshotting, isFalse);
      expect(enabled.allowSnapshotting, isTrue);
      final List<bool> observed = <bool>[];
      void listener() => observed.add(controller.allowSnapshotting);
      controller.addListener(listener);

      controller.allowSnapshotting = false;
      expect(observed, isEmpty);
      controller.clear();
      controller.allowSnapshotting = true;
      controller.allowSnapshotting = true;
      controller.clear();
      controller.allowSnapshotting = false;
      controller.clear();
      expect(observed, <bool>[false, true, true, false, false]);

      controller.removeListener(listener);
      controller.clear();
      expect(observed, hasLength(5));
      controller.dispose();
      enabled.dispose();
      expect(controller.clear, throwsStateError);
    },
  );
}
