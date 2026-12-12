import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

final class _QuadraticScaler extends TextScaler {
  const _QuadraticScaler();

  @override
  double scale(double fontSize) => fontSize * fontSize / 10;

  @override
  double get textScaleFactor => throw UnimplementedError();
}

TextPainter _painter(double root, double override, TextScaler scaler) {
  return TextPainter(
    textDirection: TextDirection.ltr,
    textScaler: scaler,
    text: TextSpan(
      text: 'A',
      style: TextStyle(fontSize: root),
      children: <InlineSpan>[
        const TextSpan(text: 'B'),
        TextSpan(text: 'C', style: TextStyle(fontSize: override)),
      ],
    ),
  )..layout(maxWidth: 220);
}

void main() {
  test('explicit and inherited rich text runs each scale once', () {
    void expectEquivalent(TextScaler scaler, double root, double override) {
      final actual = _painter(10, 20, scaler);
      final expected = _painter(root, override, TextScaler.noScaling);
      addTearDown(actual.dispose);
      addTearDown(expected.dispose);
      expect(actual.size, expected.size);
      for (var i = 0; i < 3; ++i) {
        final selection = TextSelection(baseOffset: i, extentOffset: i + 1);
        expect(actual.getBoxesForSelection(selection), expected.getBoxesForSelection(selection));
        expect(
          actual.getOffsetForCaret(TextPosition(offset: i), Rect.zero),
          expected.getOffsetForCaret(TextPosition(offset: i), Rect.zero),
        );
      }
    }

    expectEquivalent(const _QuadraticScaler(), 10, 40);
    expectEquivalent(TextScaler.linear(2), 20, 40);
  });
}
