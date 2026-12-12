import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the original negative-coordinate notch removes the overlapping upper right', () {
    const host = Rect.fromLTWH(-200, -100, 50, 100);
    const guest = Rect.fromLTWH(-175, -110, 100, 100);
    const border = RoundedRectangleBorder();
    const shape = AutomaticNotchedShape(border, border);
    final actual = shape.getOuterPath(host, guest);
    final uncut = shape.getOuterPath(host, null);
    final withoutGuestBorder = const AutomaticNotchedShape(border)
        .getOuterPath(host, guest);
    final uncutExpected = Path()..addRect(host);
    final expected = Path()
      ..moveTo(-200, -100)
      ..lineTo(-175, -100)
      ..lineTo(-175, -10)
      ..lineTo(-150, -10)
      ..lineTo(-150, 0)
      ..lineTo(-200, 0)
      ..close();
    for (var i = 0; i < 100; ++i) {
      for (var j = 0; j < 100; ++j) {
        final p = Offset(-300 + (i + 0.5) * 6, -300 + (j + 0.5) * 6);
        expect(actual.contains(p), expected.contains(p), reason: '$p');
        expect(uncut.contains(p), uncutExpected.contains(p), reason: '$p');
        expect(
          withoutGuestBorder.contains(p),
          uncutExpected.contains(p),
          reason: '$p',
        );
      }
    }
    final literalOriginal = Path()
      ..moveTo(-200, -100)
      ..lineTo(-150, -100)
      ..lineTo(-150, -10)
      ..lineTo(-175, -10)
      ..lineTo(-175, 0)
      ..lineTo(-200, 0)
      ..close();
    for (var i = 0; i < 100; ++i) {
      for (var j = 0; j < 100; ++j) {
        final point = Offset(i * 6.0, j * 6.0);
        // The unchanged original ignores its negative comparison origin.
        expect(actual.contains(point), literalOriginal.contains(point));
      }
    }
    expect(literalOriginal.contains(const Offset(-171, -99)), isTrue);
    expect(literalOriginal.contains(const Offset(-171, -5)), isFalse);
    expect(actual.contains(const Offset(-171, -99)), isFalse);
    expect(actual.contains(const Offset(-171, -5)), isTrue);
    expect(
      shape.getOuterPath(host, null).contains(const Offset(-171, -99)),
      isTrue,
    );
  });

  test(
    'a curved automatic notch clips the overlap and preserves an interior hole',
    () {
      const Rect host = Rect.fromLTWH(0, 0, 200, 100);
      final hostBorder = RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
      );
      const CircleBorder guestBorder = CircleBorder();
      final shape = AutomaticNotchedShape(hostBorder, guestBorder);
      final wholeHost = hostBorder.getOuterPath(host);
      for (final guest in [
        const Rect.fromLTWH(95, -15, 60, 60),
        const Rect.fromLTWH(95, 20, 50, 50),
      ]) {
        final actual = shape.getOuterPath(host, guest);
        final cutout = guestBorder.getOuterPath(guest);
        for (var x = -15; x < 215; ++x) {
          for (var y = -20; y < 120; ++y) {
            final point = Offset(x + 0.37, y + 0.41);
            expect(
              actual.contains(point),
              wholeHost.contains(point) && !cutout.contains(point),
              reason: 'guest $guest, point $point',
            );
          }
        }
      }
    },
  );
}
