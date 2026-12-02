import 'package:flutter/foundation.dart' show FlutterError;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const rowId = ValueKey<String>('row');
const builtId = ValueKey<String>('built');
const peerId = ValueKey<String>('peer');
const columnId = ValueKey<String>('column');

Widget row(Widget middle) => Row(
  key: rowId,
  children: [
    const SizedBox(width: 20, height: 10),
    middle,
    const Expanded(child: SizedBox(key: peerId, width: 15, height: 10)),
  ],
);

Widget host(Widget child, double width, double height) => Directionality(
  textDirection: TextDirection.ltr,
  child: Center(
    child: SizedBox(
      width: width,
      height: height,
      child: Center(child: child),
    ),
  ),
);

void verifyRow(WidgetTester tester, double width, double middle) {
  final rect = tester.getRect(find.byKey(rowId));
  expect(rect.size, Size(width, 10));
  expect(
    tester.getRect(find.byKey(builtId)),
    Rect.fromLTWH(rect.left + 20, rect.top, middle, 10),
  );
  expect(
    tester.getRect(find.byKey(peerId)),
    Rect.fromLTWH(rect.left + 20 + middle, rect.top, 15, 10),
  );
}

void main() {
  testWidgets(
    'IntrinsicWidth can size a row with two direct Expanded children',
    (tester) async {
      await tester.pumpWidget(
        host(
          IntrinsicWidth(
            child: row(
              const Expanded(
                child: SizedBox(key: builtId, width: 5, height: 10),
              ),
            ),
          ),
          100,
          20,
        ),
      );
      verifyRow(tester, 50, 15);
    },
  );

  testWidgets(
    'a stateful flex change also updates the mounted intrinsic width',
    (tester) async {
      var flex = 1;
      var builds = 0;
      late StateSetter update;
      await tester.pumpWidget(
        host(
          IntrinsicWidth(
            child: Builder(
              builder: (_) => row(
                StatefulBuilder(
                  builder: (_, setState) {
                    builds++;
                    update = setState;
                    return Expanded(
                      flex: flex,
                      child: const SizedBox(key: builtId, width: 5, height: 10),
                    );
                  },
                ),
              ),
            ),
          ),
          100,
          20,
        ),
      );
      final initial = tester.element(find.byKey(builtId));
      final render = tester.renderObject(find.byKey(builtId));
      for (final (index, factor, width, middle) in [
        (1, 1, 50.0, 15.0),
        (2, 3, 80.0, 45.0),
        (3, 1, 50.0, 15.0),
      ]) {
        if (factor != flex) {
          update(() => flex = factor);
          await tester.pump();
        }
        expect(builds, index);
        verifyRow(tester, width, middle);
        expect(tester.element(find.byKey(builtId)), same(initial));
        expect(tester.renderObject(find.byKey(builtId)), same(render));
      }
    },
  );

  testWidgets('IntrinsicHeight can size a column with Expanded children', (
    tester,
  ) async {
    await tester.pumpWidget(
      host(
        const IntrinsicHeight(
          child: Column(
            key: columnId,
            children: [
              SizedBox(width: 10, height: 20),
              Expanded(child: SizedBox(key: builtId, width: 10, height: 5)),
              Expanded(child: SizedBox(key: peerId, width: 10, height: 15)),
            ],
          ),
        ),
        20,
        100,
      ),
    );
    final box = tester.getRect(find.byKey(columnId));
    expect(box.size, const Size(10, 50));
    expect(
      tester.getRect(find.byKey(builtId)),
      Rect.fromLTWH(box.left, box.top + 20, 10, 15),
    );
    expect(
      tester.getRect(find.byKey(peerId)),
      Rect.fromLTWH(box.left, box.top + 35, 10, 15),
    );
  });

  testWidgets('a genuinely unbounded Expanded row still reports a flex error', (
    tester,
  ) async {
    final errors = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) => errors.add(details.exceptionAsString());
    try {
      await tester.pumpWidget(
        host(
          UnconstrainedBox(
            constrainedAxis: Axis.vertical,
            child: row(
              const Expanded(
                child: SizedBox(key: builtId, width: 5, height: 10),
              ),
            ),
          ),
          100,
          20,
        ),
      );
      await tester.pumpWidget(const SizedBox.shrink());
    } finally {
      FlutterError.onError = previous;
    }
    expect(
      errors,
      contains(
        contains(
          'RenderFlex children have non-zero flex but incoming width constraints are unbounded.',
        ),
      ),
    );
  });
}
