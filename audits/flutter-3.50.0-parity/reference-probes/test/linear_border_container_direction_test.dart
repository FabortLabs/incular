import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a LinearBorder moves its reserved start inset on direction change',
    (WidgetTester tester) async {
      const content = ValueKey('content');
      const box = ValueKey('box');
      final shape = LinearBorder.start(
        side: const BorderSide(color: Color(0xFF000000), width: 8),
      ).copyWith(top: const LinearBorderEdge());
      final decoration = ShapeDecoration(shape: shape);
      final body = Container(
        key: box,
        width: 100,
        height: 60,
        decoration: decoration,
        child: const SizedBox.expand(key: content),
      );
      Object? retained;
      for (final (direction, x, right) in [
        (TextDirection.ltr, 8.0, 0.0),
        (TextDirection.rtl, 0.0, 8.0),
        (TextDirection.ltr, 8.0, 0.0),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: direction,
            child: Center(child: body),
          ),
        );
        expect(
          decoration.padding.resolve(direction),
          EdgeInsets.fromLTRB(x, 8, right, 0),
        );
        final child = find.byKey(content);
        retained ??= tester.renderObject(child);
        expect(tester.renderObject(child), same(retained));
        expect(tester.getSize(child), const Size(92, 52));
        expect(
          tester.getTopLeft(child) - tester.getTopLeft(find.byKey(box)),
          Offset(x, 8),
        );
      }
    },
  );
}
