import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a dry intrinsic baseline uses proposed bounds, not the last real layout',
    (tester) async {
      const proxyKey = ValueKey('proxy');
      const textKey = ValueKey('text');

      for (final byWidth in [false, true]) {
        final room = byWidth
            ? const BoxConstraints(maxWidth: 100, maxHeight: 80)
            : const BoxConstraints(maxWidth: 100, minHeight: 64, maxHeight: 64);
        final cap = byWidth
            ? const BoxConstraints(maxWidth: 100, maxHeight: 50)
            : const BoxConstraints(maxWidth: 100, minHeight: 50, maxHeight: 50);
        const child = Align(
          alignment: Alignment.bottomLeft,
          child: Text(
            'a',
            key: textKey,
            textDirection: TextDirection.ltr,
            style: TextStyle(fontFamily: 'FlutterTest', fontSize: 32),
          ),
        );
        Widget frame(BoxConstraints constraints) => Center(
          child: ConstrainedBox(
            constraints: constraints,
            child: byWidth
                ? const IntrinsicWidth(
                    key: proxyKey,
                    stepHeight: 64,
                    child: child,
                  )
                : const IntrinsicHeight(key: proxyKey, child: child),
          ),
        );
        double childTop() =>
            tester.getTopLeft(find.byKey(textKey)).dy -
            tester.getTopLeft(find.byKey(proxyKey)).dy;

        await tester.pumpWidget(frame(room));
        final proxy = tester.renderObject<RenderBox>(find.byKey(proxyKey));
        expect(proxy.size.height, 64);
        expect(childTop(), 32);
        expect(proxy.getDryBaseline(room, TextBaseline.alphabetic), 56);
        expect(proxy.getDryBaseline(cap, TextBaseline.alphabetic), 42);
        expect(proxy.size.height, 64);
        expect(childTop(), 32);

        await tester.pumpWidget(frame(cap));
        expect(proxy.size.height, 50);
        expect(childTop(), 18);
      }
    },
  );
}
