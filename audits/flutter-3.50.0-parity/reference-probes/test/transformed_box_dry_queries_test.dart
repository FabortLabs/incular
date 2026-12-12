import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('constraint mapper changes only the queried cross axis', (
    tester,
  ) async {
    const transformed = BoxConstraints(maxWidth: 40, maxHeight: 200);
    await tester.pumpWidget(
      const Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 150,
            height: 200,
            child: ConstraintsTransformBox(
              constraintsTransform: _map,
              child: Text(
                'word word word word',
                style: TextStyle(fontSize: 14),
              ),
            ),
          ),
        ),
      ),
    );
    final box = tester.renderObject<RenderConstraintsTransformBox>(
      find.byType(ConstraintsTransformBox),
    );
    final child = box.child!;
    final wrapped = child.getMinIntrinsicHeight(40);
    expect(wrapped, greaterThan(child.getMinIntrinsicHeight(150)));
    expect(box.getMinIntrinsicHeight(150), wrapped);
    final natural = child.getMaxIntrinsicWidth(200);
    expect(natural, greaterThan(40));
    expect(box.getMaxIntrinsicWidth(100), natural);

    final measured = child.getDryLayout(transformed);
    expect(
      box.getDryLayout(const BoxConstraints(maxWidth: 150, maxHeight: 200)),
      measured,
    );
    final tight = BoxConstraints.tight(const Size(150, 200));
    expect(box.getDryLayout(tight), const Size(150, 200));
    final baseline = child.getDryBaseline(
      transformed,
      TextBaseline.alphabetic,
    )!;
    expect(
      box.getDryBaseline(tight, TextBaseline.alphabetic),
      baseline + (200 - measured.height) / 2,
    );
    expect(box.size, const Size(150, 200));
    expect(child.size, measured);
  });
}

BoxConstraints _map(BoxConstraints _) =>
    const BoxConstraints(maxWidth: 40, maxHeight: 200);
