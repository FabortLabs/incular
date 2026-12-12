// Focused probes against the pinned Flutter framework, independent of Incular.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('retained device builder observes only media orientation', (
    tester,
  ) async {
    final media = ValueNotifier<MediaQueryData>(
      const MediaQueryData(size: Size(600, 800)),
    );
    addTearDown(media.dispose);
    final reads = <Orientation>[];
    final stable = DeviceOrientationBuilder(
      builder: (context, orientation) {
        reads.add(orientation);
        return const SizedBox.shrink();
      },
    );
    await tester.pumpWidget(
      ValueListenableBuilder<MediaQueryData>(
        valueListenable: media,
        child: stable,
        builder: (context, value, child) =>
            MediaQuery(data: value, child: child!),
      ),
    );
    media.value = media.value.copyWith(size: const Size(601, 800));
    await tester.pump();
    media.value = media.value.copyWith(textScaler: TextScaler.linear(2));
    await tester.pump();
    media.value = media.value.copyWith(size: const Size(800, 600));
    await tester.pump();

    expect(reads, <Orientation>[Orientation.portrait, Orientation.landscape]);
  });

  testWidgets('fully unbounded and square slots prefer portrait', (
    tester,
  ) async {
    for (final unbounded in <bool>[false, true]) {
      Orientation? result;
      final child = OrientationBuilder(
        builder: (context, orientation) {
          result = orientation;
          return const SizedBox.square(dimension: 12);
        },
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: unbounded
              ? UnconstrainedBox(child: child)
              : Center(child: SizedBox.square(dimension: 100, child: child)),
        ),
      );
      expect(result, Orientation.portrait);
    }
  });
}
