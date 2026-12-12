import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a scaled font and force-strut match their explicit pixel sizes', () {
    TextPainter painter(double font, double strut, TextScaler scaler) {
      return TextPainter(
        text: TextSpan(
          text: 'AAA\nAAAA',
          style: TextStyle(fontSize: font),
        ),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
        strutStyle: StrutStyle(fontSize: strut, forceStrutHeight: true),
      )..layout(maxWidth: 250);
    }

    final scaled = painter(10, 12, const TextScaler.linear(2.5));
    final explicit = painter(25, 30, TextScaler.noScaling);
    addTearDown(scaled.dispose);
    addTearDown(explicit.dispose);
    expect(scaled.width, explicit.width);
    expect(scaled.height, explicit.height);
    expect(scaled.preferredLineHeight, explicit.preferredLineHeight);
    expect(
      scaled.computeDistanceToActualBaseline(TextBaseline.alphabetic),
      explicit.computeDistanceToActualBaseline(TextBaseline.alphabetic),
    );
    expect(explicit.width, 100);
  });
}
