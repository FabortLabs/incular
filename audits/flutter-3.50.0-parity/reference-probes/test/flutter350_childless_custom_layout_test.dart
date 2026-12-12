import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _SizeDelegate extends SingleChildLayoutDelegate {
  _SizeDelegate(this.size) : super(relayout: size);

  final ValueNotifier<Size> size;
  var measuredChildren = 0;
  var positionedChildren = 0;

  @override
  Size getSize(BoxConstraints constraints) => size.value;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    measuredChildren += 1;
    return BoxConstraints.tight(size.value);
  }

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    positionedChildren += 1;
    return Offset.zero;
  }

  @override
  bool shouldRelayout(_SizeDelegate oldDelegate) => size != oldDelegate.size;
}

void main() {
  testWidgets('A childless layout listens without ever laying out a child', (
    tester,
  ) async {
    final size = ValueNotifier(const Size(100, 200));
    addTearDown(size.dispose);
    final delegate = _SizeDelegate(size);
    const key = ValueKey('layout');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: CustomSingleChildLayout(key: key, delegate: delegate),
        ),
      ),
    );
    final element = tester.element(find.byKey(key));
    final render = element.renderObject;
    expect(tester.getSize(find.byKey(key)), const Size(100, 200));

    size.value = const Size(150, 240);
    await tester.pump();
    expect(tester.getSize(find.byKey(key)), const Size(150, 240));
    expect(tester.element(find.byKey(key)), same(element));
    expect(element.renderObject, same(render));
    expect(delegate.measuredChildren, 0);
    expect(delegate.positionedChildren, 0);
  });
}
