import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'FittedBox dry sizes the unconstrained child before applying parent bounds',
    () {
      const widthLock = BoxConstraints(
        minWidth: 200,
        maxWidth: 200,
        maxHeight: 300,
      );
      const cap = BoxConstraints(maxWidth: 80, maxHeight: 200);
      for (final fit in BoxFit.values) {
        final child = RenderConstrainedBox(
          additionalConstraints: const BoxConstraints.tightFor(
            width: 100,
            height: 50,
          ),
        );
        final box = RenderFittedBox(fit: fit, child: child);
        final expected = fit == BoxFit.scaleDown
            ? const Size(200, 50)
            : const Size(200, 100);
        expect(box.getDryLayout(widthLock), expected);
        expect(box.hasSize, false);
        box.layout(widthLock);
        expect(child.size, const Size(100, 50));
        expect(box.getDryLayout(cap), const Size(80, 40));
        expect(box.size, expected);
        expect(child.size, const Size(100, 50));
        box.child = null;
        child.dispose();
        box.dispose();
      }
    },
  );

  test('dry baseline is the unscaled baseline of the unconstrained text', () {
    final text = RenderParagraph(
      const TextSpan(
        text: 'a',
        style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
      ),
      textDirection: TextDirection.ltr,
    );
    final box = RenderFittedBox(child: text);
    const bounds = BoxConstraints.tightFor(width: 100, height: 70);
    expect(box.getDryLayout(bounds), bounds.smallest);
    expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), 12);
    expect(box.hasSize, false);
    expect(text.hasSize, false);
    box.child = null;
    text.dispose();
    box.dispose();
  });
  test('FittedBox forwards intrinsic cross-axis queries without applying its paint fit', () {
    for (final fit in [BoxFit.scaleDown, BoxFit.cover]) {
      final leaf = RenderConstrainedBox(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 25,
          height: 10,
        ),
      );
      final child = RenderAspectRatio(aspectRatio: 2, child: leaf);
      final box = RenderFittedBox(fit: fit, child: child);
      expect(box.getMinIntrinsicWidth(30), 60);
      expect(box.getMaxIntrinsicWidth(30), 60);
      expect(box.getMinIntrinsicHeight(80), 40);
      expect(box.getMaxIntrinsicHeight(80), 40);
      expect(box.getMaxIntrinsicWidth(double.infinity), 25);
      expect(box.hasSize, false);
      expect(child.hasSize, false);
      box.child = null;
      child.child = null;
      leaf.dispose();
      child.dispose();
      box.dispose();
    }
  });

  testWidgets('an intrinsic FittedBox cannot execute a LayoutBuilder', (
    tester,
  ) async {
    var calls = 0;
    final errors = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) => errors.add(details.exceptionAsString());
    try {
      await tester.pumpWidget(
        Center(
          child: IntrinsicWidth(
            child: FittedBox(
              child: LayoutBuilder(
                builder: (_, _) {
                  calls++;
                  return const SizedBox.shrink();
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpWidget(const SizedBox.shrink());
    } finally {
      FlutterError.onError = previous;
    }
    expect(
      errors.any(
        (error) => error.startsWith(
          'LayoutBuilder does not support returning intrinsic dimensions.',
        ),
      ),
      true,
    );
    expect(calls, 0);
  });
}
