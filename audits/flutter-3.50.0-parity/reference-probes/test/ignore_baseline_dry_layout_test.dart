import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'IgnoreBaseline preserves a child’s dry size but not its baseline',
    (tester) async {
      const bounds = BoxConstraints(maxWidth: 100, maxHeight: 100);
      Widget letter(double size, {Key? key}) => Text(
        'a',
        key: key,
        style: TextStyle(fontFamily: 'FlutterTest', fontSize: size),
        textDirection: TextDirection.ltr,
      );
      const shortKey = ValueKey('short');
      for (final (ignore, baseline, shortTop) in [
        (true, 12.0, 0.0),
        (false, 36.0, 24.0),
      ]) {
        final tall = letter(48);
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: Row(
                textDirection: TextDirection.ltr,
                crossAxisAlignment: CrossAxisAlignment.baseline,
                textBaseline: TextBaseline.alphabetic,
                mainAxisSize: MainAxisSize.min,
                children: [
                  ignore ? IgnoreBaseline(child: tall) : tall,
                  letter(16, key: shortKey),
                ],
              ),
            ),
          ),
        );
        final rowFinder = find.byType(Row);
        final row = tester.renderObject<RenderFlex>(rowFinder);
        final dy =
            tester.getTopLeft(find.byKey(shortKey)).dy -
            tester.getTopLeft(rowFinder).dy;
        expect(row.getDryLayout(bounds), const Size(64, 48));
        expect(row.getDryBaseline(bounds, TextBaseline.alphabetic), baseline);
        expect(row.size, const Size(64, 48));
        expect(dy, shortTop);
      }
    },
  );
}
