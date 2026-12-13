import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a uniform scale conflicts with either explicit axis', () {
    expect(() => Transform.scale(scale: 1, scaleX: 1), throwsAssertionError);
    expect(() => Transform.scale(scale: 1, scaleY: 1), throwsAssertionError);
  });

  testWidgets('an omitted scale axis defaults to one around the center', (
    tester,
  ) async {
    const target = ValueKey<String>('scale child');
    for (final (x, y, width, height) in [
      (1.5, null, 225.0, 100.0),
      (null, 1.25, 150.0, 125.0),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 400,
              child: Center(
                child: Transform.scale(
                  scaleX: x,
                  scaleY: y,
                  child: const SizedBox(width: 150, height: 100, key: target),
                ),
              ),
            ),
          ),
        ),
      );
      final child = find.byKey(target);
      expect(tester.getSize(child), const Size(150, 100));
      expect(
        tester.getRect(child),
        Rect.fromCenter(
          center: const Offset(400, 300),
          width: width,
          height: height,
        ),
      );
    }
  });
}
