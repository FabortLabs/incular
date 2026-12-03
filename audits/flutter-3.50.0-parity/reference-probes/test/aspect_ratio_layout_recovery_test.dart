import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'the pinned aspect ratio keeps its dry-layout assertion until it remounts',
    (tester) async {
      const aspect = ValueKey('retained ratio');
      const child = ValueKey('retained child');
      Widget scene(double maxHeight) => Directionality(
        textDirection: TextDirection.ltr,
        child: OverflowBox(
          minWidth: 0,
          maxWidth: double.infinity,
          minHeight: 0,
          maxHeight: maxHeight,
          child: const AspectRatio(
            key: aspect,
            aspectRatio: 0.5,
            child: SizedBox(key: child, width: 90, height: 70),
          ),
        ),
      );

      final errors = <FlutterErrorDetails>[];
      final previous = FlutterError.onError;
      FlutterError.onError = errors.add;
      try {
        await tester.pumpWidget(scene(double.infinity));
        final before = tester.element(find.byKey(aspect));
        final originalChild = tester.element(find.byKey(child));
        expect(
          errors.any(
            (error) => error.exceptionAsString().contains(
              'RenderAspectRatio has unbounded constraints',
            ),
          ),
          isTrue,
        );
        errors.clear();
        await tester.pumpWidget(scene(90));
        expect(tester.element(find.byKey(aspect)), same(before));
        expect(tester.element(find.byKey(child)), same(originalChild));
        expect(
          errors.first.exceptionAsString(),
          contains('!_computingThisDryLayout'),
        );
        expect(
          tester.renderObject<RenderAspectRatio>(find.byKey(aspect)).hasSize,
          isFalse,
        );

        await tester.pumpWidget(const SizedBox());
        errors.clear();
        await tester.pumpWidget(scene(90));
        expect(errors, isEmpty);
        expect(tester.element(find.byKey(aspect)), isNot(same(before)));
        expect(tester.getSize(find.byKey(aspect)), const Size(45, 90));
        expect(tester.getSize(find.byKey(child)), const Size(45, 90));
      } finally {
        FlutterError.onError = previous;
      }
    },
  );
}
