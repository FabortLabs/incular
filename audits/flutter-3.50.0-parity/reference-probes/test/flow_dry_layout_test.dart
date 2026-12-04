import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class ProbeFlow extends FlowDelegate {
  int sizes = 0;
  int childLayouts = 0;
  int paints = 0;

  @override
  Size getSize(BoxConstraints constraints) {
    sizes++;
    return const Size(50, 40);
  }

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) {
    childLayouts++;
    return constraints;
  }

  @override
  void paintChildren(FlowPaintingContext context) {
    paints++;
    context.paintChild(0);
  }

  @override
  bool shouldRepaint(ProbeFlow oldDelegate) => true;
}

void main() {
  test('Flow dry and intrinsic size do not layout or paint its children', () {
    final delegate = ProbeFlow();
    final child = RenderConstrainedBox(
      additionalConstraints: const BoxConstraints.tightFor(width: 5, height: 5),
    );
    final flow = RenderFlow(delegate: delegate, children: [child]);
    const room = BoxConstraints(maxWidth: 100, maxHeight: 100);
    const cap = BoxConstraints(maxWidth: 32, maxHeight: 25);
    expect(flow.getDryLayout(room), const Size(50, 40));
    expect(flow.getDryLayout(cap), const Size(32, 25));
    expect(flow.getMaxIntrinsicWidth(25), 50);
    expect(delegate.sizes, 3);
    expect(delegate.childLayouts, 0);
    expect(delegate.paints, 0);
    expect(child.hasSize, false);
    flow.layout(room);
    expect(flow.size, const Size(50, 40));
    expect(delegate.childLayouts, 1);
    expect(delegate.paints, 0);
    flow.remove(child);
    child.dispose();
    flow.dispose();
  });
}
