import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void triangle(ui.Path path, {bool reverse = false}) {
  path.moveTo(10, 10);
  if (reverse) {
    path.lineTo(30, 30);
    path.lineTo(30, 10);
  } else {
    path.lineTo(30, 10);
    path.lineTo(30, 30);
  }
}

class OpenTriangleClipper extends CustomClipper<ui.Path> {
  @override
  ui.Path getClip(ui.Size size) {
    final path = ui.Path();
    triangle(path);
    return path;
  }

  @override
  bool shouldReclip(covariant OpenTriangleClipper oldClipper) => false;
}

void main() {
  test('path containment fills an open arc as though joined by a chord', () {
    final path = ui.Path()
      ..moveTo(100, 50)
      ..arcToPoint(
        const ui.Offset(60, 70),
        radius: const ui.Radius.elliptical(10, 5),
      );
    expect(path.computeMetrics().single.isClosed, isFalse);
    expect(path.contains(const ui.Offset(90, 65)), isTrue);
    expect(path.contains(const ui.Offset(70, 55)), isFalse);
  });

  test(
    'open polygon containment matches closed fill without changing its stroke',
    () {
      final open = ui.Path();
      triangle(open);
      final closed = ui.Path.from(open)..close();
      for (final (point, expected) in [
        (const ui.Offset(24, 16), true),
        (const ui.Offset(16, 24), false),
        (const ui.Offset(36, 16), false),
        (const ui.Offset(20, 20), true),
      ]) {
        expect(closed.contains(point), expected);
        expect(open.contains(point), expected);
      }
      expect(open.computeMetrics().single.isClosed, isFalse);
      expect(closed.computeMetrics().single.isClosed, isTrue);
    },
  );

  test(
    'each implicit edge contributes independently to the chosen fill rule',
    () {
      const inside = ui.Offset(24, 16);
      const outside = ui.Offset(16, 24);
      final doubled = ui.Path();
      triangle(doubled);
      triangle(doubled);
      doubled.moveTo(80, 80);
      expect(doubled.computeMetrics().length, 2);
      expect(doubled.contains(inside), isTrue);
      expect(doubled.contains(outside), isFalse);
      doubled.fillType = ui.PathFillType.evenOdd;
      expect(doubled.contains(inside), isFalse);
      final cancelled = ui.Path();
      triangle(cancelled);
      triangle(cancelled, reverse: true);
      expect(cancelled.contains(inside), isFalse);
      expect(cancelled.contains(outside), isFalse);
    },
  );
  testWidgets('an open custom clip hits only its filled region', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(
      ClipPath(
        clipper: OpenTriangleClipper(),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => taps++,
          child: const SizedBox.expand(),
        ),
      ),
    );
    for (final (x, y, count) in [
      (24.0, 16.0, 1),
      (16.0, 24.0, 1),
      (36.0, 16.0, 1),
      (20.0, 20.0, 2),
    ]) {
      await tester.tapAt(ui.Offset(x, y));
      expect(taps, count);
    }
  });
}
