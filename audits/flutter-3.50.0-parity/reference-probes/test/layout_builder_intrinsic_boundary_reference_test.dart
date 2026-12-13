import 'package:flutter/foundation.dart' show FlutterError;
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const intrinsic =
    'LayoutBuilder does not support returning intrinsic dimensions.\n'
    'Calculating the intrinsic dimensions would require running the layout '
    'callback speculatively, which might mutate the live render object tree.';
const dry =
    'The _RenderLayoutBuilder class does not support dry layout.\n'
    'Calculating the dry layout would require running the layout callback '
    'speculatively, which might mutate the live render object tree.';
const constraints = BoxConstraints.tightFor(width: 100, height: 20);

void main() {
  testWidgets('IntrinsicWidth cannot run a LayoutBuilder speculatively', (
    tester,
  ) async {
    for (final inFlex in [false, true]) {
      var builds = 0;
      final layout = LayoutBuilder(
        builder: (_, _) {
          builds++;
          return const SizedBox(width: 42, height: 10);
        },
      );
      final errors = <String>[];
      final previous = FlutterError.onError;
      FlutterError.onError = (details) =>
          errors.add(details.exceptionAsString());
      try {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: IntrinsicWidth(
                child: inFlex
                    ? Row(children: [Expanded(child: layout)])
                    : layout,
              ),
            ),
          ),
        );
        await tester.pumpWidget(const SizedBox.shrink());
      } finally {
        FlutterError.onError = previous;
      }
      expect(errors, contains(intrinsic));
      expect(builds, 0);
    }
  });

  testWidgets('a tight width skips the probe but dry queries remain invalid', (
    tester,
  ) async {
    final builds = <BoxConstraints>[];
    await tester.pumpWidget(
      Center(
        child: SizedBox(
          width: 100,
          height: 20,
          child: IntrinsicWidth(
            child: LayoutBuilder(
              builder: (_, received) {
                builds.add(received);
                return const SizedBox(width: 42, height: 10);
              },
            ),
          ),
        ),
      ),
    );
    final box = tester.renderObject<RenderBox>(find.byType(LayoutBuilder));
    expect(box.size, const Size(100, 20));
    for (final measure in [
      () => box.getMinIntrinsicWidth(20),
      () => box.getMaxIntrinsicWidth(20),
      () => box.getMinIntrinsicHeight(100),
      () => box.getMaxIntrinsicHeight(100),
    ]) {
      expect(
        measure,
        throwsA(
          isA<FlutterError>().having(
            (e) => e.toString(),
            'intrinsic diagnostic',
            intrinsic,
          ),
        ),
      );
    }
    expect(
      () => box.getDryLayout(constraints),
      throwsA(
        isA<FlutterError>().having((e) => e.toString(), 'dry diagnostic', dry),
      ),
    );
    expect(builds, [constraints]);
  });

  Widget stackFixture(bool indexed, Widget child) {
    final children = <Widget>[const SizedBox(width: 30, height: 10), child];
    return indexed
        ? IndexedStack(
            index: 1,
            textDirection: TextDirection.ltr,
            children: children,
          )
        : Stack(textDirection: TextDirection.ltr, children: children);
  }

  testWidgets(
    'participating Stack children cannot run a LayoutBuilder speculatively',
    (tester) async {
      for (final (indexed, allNullPosition) in [
        (false, false),
        (false, true),
        (true, false),
      ]) {
        var builds = 0;
        final layout = LayoutBuilder(
          builder: (_, _) {
            builds++;
            return const SizedBox(width: 42, height: 10);
          },
        );
        final errors = <String>[];
        final previous = FlutterError.onError;
        FlutterError.onError = (details) =>
            errors.add(details.exceptionAsString());
        try {
          await tester.pumpWidget(
            Center(
              child: IntrinsicWidth(
                child: stackFixture(
                  indexed,
                  allNullPosition ? Positioned(child: layout) : layout,
                ),
              ),
            ),
          );
          await tester.pumpWidget(const SizedBox.shrink());
        } finally {
          FlutterError.onError = previous;
        }
        expect(
          errors,
          contains(intrinsic),
          reason: 'indexed: $indexed; all-null: $allNullPosition',
        );
        expect(builds, 0);
      }
    },
  );

  testWidgets('positioned Stack children only run during real layout', (
    tester,
  ) async {
    for (final indexed in [false, true]) {
      final calls = <BoxConstraints>[];
      await tester.pumpWidget(
        Center(
          child: IntrinsicWidth(
            child: stackFixture(
              indexed,
              Positioned(
                left: 3,
                top: 0,
                width: 17,
                child: LayoutBuilder(
                  builder: (_, bounds) {
                    calls.add(bounds);
                    return const SizedBox(width: 42, height: 10);
                  },
                ),
              ),
            ),
          ),
        ),
      );
      expect(calls, [const BoxConstraints.tightFor(width: 17)]);
      expect(tester.getSize(find.byType(LayoutBuilder)), const Size(17, 10));
      expect(tester.getSize(find.byType(IntrinsicWidth)), const Size(30, 10));
    }
  });
}
