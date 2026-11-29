import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('global drag limits use the transformed diagonal', (tester) async {
    final key = GlobalKey();
    await tester.pumpWidget(
      Center(
        child: Transform.rotate(
          angle: math.pi / 4,
          child: DragBoundary(child: SizedBox(key: key, width: 100, height: 80)),
        ),
      ),
    );
    final context = key.currentContext!;
    final renderer = context.findRenderObject()! as RenderBox;
    final start = renderer.localToGlobal(Offset.zero);
    final end = renderer.localToGlobal(const Offset(100, 80));
    final diagonal = Rect.fromPoints(start, end);
    expect(diagonal.width, closeTo(20 * math.sqrt(0.5), 0.001));
    expect(diagonal.height, closeTo(180 * math.sqrt(0.5), 0.001));

    final global = DragBoundary.forRectOf(context);
    final clamped = global.nearestPositionWithinBoundary(const Rect.fromLTWH(-1000, -1000, 5, 5));
    expect(clamped.topLeft, diagonal.topLeft);
    expect(
      () => global.nearestPositionWithinBoundary(const Rect.fromLTWH(0, 0, 20, 20)),
      throwsA(isA<FlutterError>()),
    );

    final local = DragBoundary.forRectOf(context, useGlobalPosition: false);
    const localRect = Rect.fromLTWH(10, 10, 20, 20);
    expect(local.isWithinBoundary(localRect), isTrue);
    expect(local.nearestPositionWithinBoundary(localRect), localRect);
  });
}
