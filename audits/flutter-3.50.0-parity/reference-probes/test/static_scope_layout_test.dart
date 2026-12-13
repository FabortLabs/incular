import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LayoutProbe extends SingleChildRenderObjectWidget {
  const _LayoutProbe(this.layoutCalls, {super.key, super.child});

  final List<Size> layoutCalls;

  @override
  _LayoutRender createRenderObject(BuildContext context) =>
      _LayoutRender(layoutCalls);
}

class _LayoutRender extends RenderProxyBox {
  _LayoutRender(this.layoutCalls);
  final List<Size> layoutCalls;

  @override
  void performLayout() {
    super.performLayout();
    layoutCalls.add(size);
  }
}

void main() {
  testWidgets('Equivalent Directionality retains a paint-only child update', (
    tester,
  ) async {
    final layouts = <Size>[];
    const key = ValueKey('ink');
    Widget scene(String label, Color color) => Center(
      child: Directionality(
        textDirection: TextDirection.ltr,
        child: _LayoutProbe(
          layouts,
          key: key,
          child: Text(label, style: TextStyle(fontSize: 24, color: color)),
        ),
      ),
    );

    await tester.pumpWidget(scene('M', const Color(0xffffffff)));
    final size = tester.getSize(find.byKey(key));
    final before = layouts.length;
    expect(before, greaterThan(0));
    final render = tester.renderObject(find.byKey(key));
    await tester.pumpWidget(scene('M', const Color(0xff000000)));
    expect(layouts.length, before);
    expect(tester.renderObject(find.byKey(key)), same(render));
    expect(tester.getSize(find.byKey(key)), size);

    await tester.pumpWidget(scene('MMMM', const Color(0xff000000)));
    expect(layouts.length, greaterThan(before));
    expect(tester.getSize(find.byKey(key)).width, greaterThan(size.width));
    expect(tester.renderObject(find.byKey(key)), same(render));
  });
}
