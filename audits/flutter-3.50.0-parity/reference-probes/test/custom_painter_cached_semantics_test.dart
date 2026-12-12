import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Painter extends CustomPainter {
  const _Painter(
    this.label,
    this.builds, {
    this.refresh = false,
    this.hasRegions = true,
  });

  final String label;
  final List<(String, Size)> builds;
  final bool refresh;
  final bool hasRegions;

  @override
  void paint(Canvas canvas, Size size) {}

  @override
  bool shouldRepaint(_Painter oldDelegate) => false;

  @override
  bool shouldRebuildSemantics(_Painter oldDelegate) => refresh;

  @override
  SemanticsBuilderCallback? get semanticsBuilder => hasRegions
      ? (Size size) {
          builds.add((label, size));
          return <CustomPainterSemantics>[
            CustomPainterSemantics(
              key: const ValueKey<String>('region'),
              rect: Rect.fromLTWH(1, 1, size.width / 2, 12),
              properties: SemanticsProperties(
                label: label,
                textDirection: TextDirection.ltr,
              ),
            ),
          ];
        }
      : null;
}

void main() {
  testWidgets('resize refreshes the pending semantics callback', (
    WidgetTester tester,
  ) async {
    final builds = <(String, Size)>[];
    final old = _Painter('original', builds);
    final pending = _Painter('pending', builds);
    Future<void> frame(CustomPainter painter, double size) async {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: size,
              child: CustomPaint(painter: painter),
            ),
          ),
        ),
      );
    }

    SemanticsNode findRegion(String label) {
      SemanticsNode? found;
      bool visit(SemanticsNode node) {
        if (node.label == label) {
          found = node;
          return false;
        }
        node.visitChildren(visit);
        return found == null;
      }

      visit(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
      return found!;
    }

    await frame(old, 100);
    final id = findRegion('original').id;
    expect(builds, <(String, Size)>[('original', const Size.square(100))]);
    builds.clear();

    await frame(pending, 100);
    expect(builds, isEmpty);
    expect(findRegion('original').id, id);
    await frame(pending, 120);
    expect(builds, <(String, Size)>[('pending', const Size.square(120))]);
    final region = findRegion('pending');
    expect(region.id, id);
    expect(region.rect, const Rect.fromLTWH(1, 1, 60, 12));

    builds.clear();
    await frame(_Painter('accepted', builds, refresh: true), 120);
    expect(builds, <(String, Size)>[('accepted', const Size.square(120))]);
    expect(findRegion('accepted').id, id);
  });
  testWidgets('either painter can refresh the shared semantics boundary', (
    tester,
  ) async {
    final builds = <(String, Size)>[];
    Future<void> frame(CustomPainter background, CustomPainter foreground) {
      return tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 100,
              child: CustomPaint(
                painter: background,
                foregroundPainter: foreground,
              ),
            ),
          ),
        ),
      );
    }

    final stableForeground = _Painter('foreground', builds);
    await frame(_Painter('background', builds), stableForeground);
    expect(builds.map((row) => row.$1), ['background', 'foreground']);
    builds.clear();

    final pending = _Painter('pending', builds);
    await frame(pending, stableForeground);
    expect(builds, isEmpty);

    final refresh = _Painter('new foreground', builds, refresh: true);
    await frame(pending, refresh);
    expect(builds.map((row) => row.$1), ['pending', 'new foreground']);
    builds.clear();

    final suppress = _Painter('removed', builds, hasRegions: false);
    await frame(suppress, refresh);
    expect(builds, isEmpty);

    await frame(suppress, _Painter('newer foreground', builds, refresh: true));
    expect(builds.map((row) => row.$1), ['newer foreground']);
  });
}
