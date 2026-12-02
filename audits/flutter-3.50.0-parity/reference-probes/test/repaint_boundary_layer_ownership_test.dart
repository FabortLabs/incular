import 'dart:ui' show Color, Paint;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _BoundaryWidget extends LeafRenderObjectWidget {
  const _BoundaryWidget();

  @override
  _Boundary createRenderObject(BuildContext context) => _Boundary();
}

class _Boundary extends RenderBox {
  bool faulty = true;
  int successfulPaints = 0;

  @override
  bool get isRepaintBoundary => true;

  @override
  void performLayout() {
    size = constraints.smallest;
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (faulty) {
      layer = OpacityLayer(alpha: 50);
      return;
    }
    successfulPaints++;
    context.canvas.drawRect(offset & size, Paint()..color = const Color(0xFF000000));
  }
}

void main() {
  testWidgets('rejected layer replacement keeps the original boundary for retry', (tester) async {
    await tester.pumpWidget(const Opacity(opacity: 0.8, child: _BoundaryWidget()));
    expect(tester.takeException().toString(), contains('Attempted to set a layer to a repaint boundary render object.'));
    final render = tester.renderObject<_Boundary>(find.byType(_BoundaryWidget));
    final layer = render.debugLayer;
    expect(layer, isA<OffsetLayer>());
    expect(render.successfulPaints, 0);
    render.faulty = false;
    render.markNeedsPaint();
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(render.successfulPaints, 1);
    expect(render.debugLayer, same(layer));
  });
}
