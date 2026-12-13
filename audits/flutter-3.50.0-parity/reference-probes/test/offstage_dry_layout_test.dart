import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class CountedChild extends RenderConstrainedBox {
  CountedChild()
    : super(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 42,
          height: 18,
        ),
      );

  int dryCalls = 0;
  int realCalls = 0;

  @override
  Size computeDryLayout(BoxConstraints constraints) {
    dryCalls++;
    return super.computeDryLayout(constraints);
  }

  @override
  void performLayout() {
    realCalls++;
    super.performLayout();
  }
}

class ReadBaseline extends SingleChildRenderObjectWidget {
  const ReadBaseline({required super.child});

  @override
  BaselineBox createRenderObject(BuildContext context) => BaselineBox();
}

class BaselineBox extends RenderProxyBox {
  double? actual;

  @override
  void performLayout() {
    super.performLayout();
    actual = child?.getDistanceToBaseline(
      TextBaseline.alphabetic,
      onlyReal: true,
    );
  }
}

void main() {
  const bounds = BoxConstraints(
    minWidth: 5,
    maxWidth: 100,
    minHeight: 8,
    maxHeight: 60,
  );

  test('offstage dry measurements never size the hidden child', () {
    final child = CountedChild();
    final box = RenderOffstage(child: child);
    expect(box.getDryLayout(bounds), const Size(5, 8));
    expect(box.getMaxIntrinsicWidth(60), 0);
    expect(box.getMinIntrinsicHeight(100), 0);
    expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), null);
    expect(child.dryCalls, 0);
    expect(child.realCalls, 0);
    box.layout(bounds);
    expect(box.size, const Size(5, 8));
    expect(child.realCalls, 1);
    box.child = null;
    child.dispose();
    box.dispose();
  });

  testWidgets(
    'Offstage forwards the retained child baseline only while visible',
    (tester) async {
      const key = ValueKey('offstage');
      const leafKey = ValueKey('text');
      Element? leaf;
      for (final (hidden, expectedSize, expectedBaseline) in [
        (true, const Size(5, 8), null),
        (false, const Size(16, 16), 12.0),
        (true, const Size(5, 8), null),
      ]) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: ReadBaseline(
                child: Offstage(
                  key: key,
                  offstage: hidden,
                  child: const Text(
                    'a',
                    key: leafKey,
                    textDirection: TextDirection.ltr,
                    style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
                  ),
                ),
              ),
            ),
          ),
        );
        final current = tester.element(
          find.byKey(leafKey, skipOffstage: false),
        );
        leaf ??= current;
        expect(current, same(leaf));
        final offstage = tester.renderObject<RenderBox>(find.byKey(key));
        final parent = tester.renderObject<BaselineBox>(
          find.byType(ReadBaseline),
        );
        expect(offstage.getDryLayout(bounds), expectedSize);
        expect(
          offstage.getDryBaseline(bounds, TextBaseline.alphabetic),
          expectedBaseline,
        );
        expect(offstage.size, expectedSize);
        expect(parent.actual, expectedBaseline);
      }
    },
  );
}
