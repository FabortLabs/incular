import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _DemandPainter extends CustomPainter {
  _DemandPainter(this.name, this.calls);

  final String name;
  final List<String> calls;

  @override
  void paint(Canvas canvas, Size size) {}

  @override
  bool shouldRepaint(_DemandPainter oldDelegate) => false;

  @override
  SemanticsBuilderCallback get semanticsBuilder => (size) {
    calls.add('$name:${size.width}×${size.height}');
    return [
      CustomPainterSemantics(
        key: ValueKey(name),
        rect: Offset.zero & size,
        properties: SemanticsProperties(
          label: name,
          textDirection: TextDirection.ltr,
        ),
      ),
    ];
  };
}

void main() {
  testWidgets('Painter regions run only when owned semantics are demanded', (
    tester,
  ) async {
    final calls = <String>[];
    final resize = ValueNotifier<double>(40);
    addTearDown(resize.dispose);
    final background = _DemandPainter('background', calls);
    final foreground = _DemandPainter('foreground', calls);
    await tester.pumpWidget(
      Center(
        child: ValueListenableBuilder<double>(
          valueListenable: resize,
          builder: (_, width, child) =>
              SizedBox(width: width, height: 20, child: child),
          child: CustomPaint(
            painter: background,
            foregroundPainter: foreground,
          ),
        ),
      ),
    );
    expect(calls, isEmpty);
    resize.value = 60;
    await tester.pumpAndSettle();
    expect(calls, isEmpty);

    final first = tester.ensureSemantics();
    await tester.pumpAndSettle();
    expect(calls, ['background:60.0×20.0', 'foreground:60.0×20.0']);
    final labels = <String>[];
    void visit(SemanticsNode node) {
      if (node.label.isNotEmpty) {
        labels.add(node.label);
        expect(node.rect.size, const Size(60, 20));
      }
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    visit(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
    expect(labels, unorderedEquals(['background', 'foreground']));

    first.dispose();
    resize.value = 80;
    await tester.pumpAndSettle();
    expect(calls, hasLength(2));

    final next = tester.ensureSemantics();
    await tester.pumpAndSettle();
    expect(calls, [
      'background:60.0×20.0',
      'foreground:60.0×20.0',
      'background:80.0×20.0',
      'foreground:80.0×20.0',
    ]);
    next.dispose();

    // Dropping and reacquiring between frames still creates a new owner.
    final renewed = tester.ensureSemantics();
    await tester.pumpAndSettle();
    expect(calls.sublist(4), ['background:80.0×20.0', 'foreground:80.0×20.0']);
    renewed.dispose();
  }, semanticsEnabled: false);
}
