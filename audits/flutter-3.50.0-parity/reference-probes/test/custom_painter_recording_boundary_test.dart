import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class RecordingPainter extends CustomPainter {
  const RecordingPainter(this.delta);

  final int delta;

  @override
  void paint(Canvas canvas, Size size) {
    for (var i = 0; i < delta; i++) {
      canvas.saveLayer(null, Paint());
    }
    for (var i = 0; i < -delta; i++) {
      canvas.restore();
    }
    if (delta == 0) {
      canvas.drawRect(
        Offset.zero & size,
        Paint()..color = const Color(0xff5263e8),
      );
    }
  }

  @override
  bool shouldRepaint(RecordingPainter oldDelegate) =>
      oldDelegate.delta != delta;
}

void main() {
  testWidgets(
    'a malformed foreground paint reports its imbalance and keeps the focused child',
    (tester) async {
      final focus = FocusNode();
      addTearDown(focus.dispose);
      final key = GlobalKey();
      Widget scene(int delta) => Center(
        child: RepaintBoundary(
          child: CustomPaint(
            foregroundPainter: RecordingPainter(delta),
            child: Focus(
              focusNode: focus,
              child: SizedBox(key: key, width: 70, height: 40),
            ),
          ),
        ),
      );
      await tester.pumpWidget(scene(0));
      final element = key.currentContext;
      final box = element!.findRenderObject();
      focus.requestFocus();
      await tester.pump();
      expect(focus.hasPrimaryFocus, true);

      for (final delta in [1, -1, 2, 0]) {
        await tester.pumpWidget(scene(delta));
        final error = tester.takeException();
        if (delta == 0) {
          expect(error, isNull);
        } else {
          expect(error, isA<FlutterError>());
          expect(
            error.toString(),
            contains(delta < 0 ? 'only call restore()' : 'pair each call'),
          );
          expect(error.toString(), contains('${delta.abs()} more time'));
        }
        expect(key.currentContext, same(element));
        expect(key.currentContext!.findRenderObject(), same(box));
        expect(focus.hasPrimaryFocus, true);
      }
    },
  );
}
