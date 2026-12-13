import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final useGlobal in [false, true]) {
    testWidgets(
      'SizedBox and ConstrainedBox have distinct lifetime, global=$useGlobal',
      (tester) async {
        final Key leafKey = useGlobal ? GlobalKey() : const ValueKey('local');
        final leaf = SizedBox.shrink(key: leafKey);
        Element? prior;
        for (final (sized, width, switchesType) in [
          (true, 40.0, false),
          (true, 60.0, false),
          (false, 60.0, true),
          (false, 40.0, false),
          (true, 40.0, true),
        ]) {
          final parent = sized
              ? SizedBox(width: width, height: 20, child: leaf)
              : ConstrainedBox(
                  constraints: BoxConstraints.tightFor(
                    width: width,
                    height: 20,
                  ),
                  child: leaf,
                );
          await tester.pumpWidget(Center(child: parent));
          final finder = find.byKey(leafKey);
          final child = tester.element(finder);
          expect(
            tester.getRect(finder),
            Rect.fromLTWH((800 - width) / 2, 290, width, 20),
          );
          if (prior != null) {
            expect(identical(child, prior), !switchesType || useGlobal);
          }
          prior = child;
        }
      },
    );
  }
}
