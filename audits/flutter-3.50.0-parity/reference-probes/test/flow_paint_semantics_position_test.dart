import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _ShiftFlow extends FlowDelegate {
  _ShiftFlow(this.shift) : super(repaint: shift);
  final ValueNotifier<double> shift;

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) =>
      BoxConstraints.tight(const Size(20, 20));

  @override
  void paintChildren(FlowPaintingContext context) {
    context.paintChild(
      0,
      transform: Matrix4.translationValues(shift.value, 20, 0),
    );
  }

  @override
  bool shouldRepaint(_ShiftFlow oldDelegate) => shift != oldDelegate.shift;
}

Offset semanticOriginInView(SemanticsNode node) {
  var point = node.rect.topLeft;
  for (
    SemanticsNode? ancestor = node;
    ancestor != null;
    ancestor = ancestor.parent
  ) {
    final transform = ancestor.transform;
    if (transform != null) point = MatrixUtils.transformPoint(transform, point);
  }
  return point;
}

void main() {
  testWidgets('Flow publishes moved bounds after semantics is invalidated', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(800, 600);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final handle = tester.ensureSemantics();
    try {
      final shift = ValueNotifier<double>(10);
      addTearDown(shift.dispose);
      const key = ValueKey('moving semantic child');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Flow(
            delegate: _ShiftFlow(shift),
            children: [
              Semantics(
                key: key,
                container: true,
                label: 'moving',
                child: const SizedBox.expand(),
              ),
            ],
          ),
        ),
      );
      final first = tester.getSemantics(find.byKey(key));
      final id = first.id;
      expect(semanticOriginInView(first), const Offset(10, 20));
      expect(first.rect.size, const Size(20, 20));
      shift.value = 50;
      await tester.pump();
      final beforeInvalidation = tester.getSemantics(find.byKey(key));
      expect(beforeInvalidation.id, id);
      expect(semanticOriginInView(beforeInvalidation), const Offset(10, 20));

      tester.renderObject(find.byKey(key)).markNeedsSemanticsUpdate();
      await tester.pump();
      final moved = tester.getSemantics(find.byKey(key));
      expect(moved.id, id);
      expect(semanticOriginInView(moved), const Offset(50, 20));
      expect(moved.rect.size, const Size(20, 20));
    } finally {
      handle.dispose();
    }
  });
}
