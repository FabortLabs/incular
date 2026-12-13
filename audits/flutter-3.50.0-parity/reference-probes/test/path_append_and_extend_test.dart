import 'dart:ui' as ui;

import 'package:flutter/widgets.dart' show Matrix4;
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('addition and extension differ at the joining contour', () {
    final source = ui.Path()
      ..moveTo(7, 12)
      ..lineTo(13, 20)
      ..moveTo(22, 43)
      ..lineTo(34, 50);
    final matrix = Matrix4.diagonal3Values(2, 3, 1);
    for (final baseState in ['empty', 'move', 'open', 'closed']) {
      for (final extend in [false, true]) {
        final base = ui.Path();
        if (baseState != 'empty') base.moveTo(40, 9);
        if (baseState == 'open' || baseState == 'closed') base.lineTo(55, 3);
        if (baseState == 'closed') base.close();
        if (extend) {
          base.extendWithPath(
            source,
            const ui.Offset(3, 5),
            matrix4: matrix.storage,
          );
        } else {
          base.addPath(source, const ui.Offset(3, 5), matrix4: matrix.storage);
        }
        final metrics = base.computeMetrics().toList();
        final reason = '$baseState extend=$extend';
        final first = switch ((baseState, extend)) {
          ('open', false) || ('closed', _) => 1,
          _ => 0,
        };
        expect(metrics.length, first + 2, reason: reason);
        final firstSource = metrics[first];
        final secondSource = metrics[first + 1];
        final hasJoin = baseState != 'empty' && extend;
        expect(
          firstSource.getTangentForOffset(0)?.position,
          hasJoin ? const ui.Offset(40, 9) : const ui.Offset(17, 41),
          reason: reason,
        );
        expect(
          firstSource.getTangentForOffset(firstSource.length)?.position,
          const ui.Offset(29, 65),
          reason: reason,
        );
        expect(
          secondSource.getTangentForOffset(0)?.position,
          const ui.Offset(47, 134),
        );
        expect(
          secondSource.getTangentForOffset(secondSource.length)?.position,
          const ui.Offset(71, 155),
        );
        expect(
          firstSource.length,
          closeTo(switch ((baseState, extend)) {
            ('open', true) => 96.72843,
            ('move', true) || ('closed', true) => 66.24094,
            _ => 26.832815,
          }, .001),
          reason: reason,
        );
      }
    }
  });

  test('a move-only source draws a connector only when extending', () {
    final source = ui.Path()..moveTo(22, 24);
    final added = ui.Path()
      ..moveTo(1, 2)
      ..lineTo(4, 6)
      ..addPath(source, ui.Offset.zero);
    expect(added.computeMetrics().length, 1);
    expect(added.getBounds(), const ui.Rect.fromLTRB(1, 2, 4, 6));
    added.relativeLineTo(1, 1);
    expect(added.computeMetrics().length, 2);
    expect(added.getBounds(), const ui.Rect.fromLTRB(1, 2, 23, 25));

    final extended = ui.Path()
      ..moveTo(1, 2)
      ..lineTo(4, 6)
      ..extendWithPath(source, ui.Offset.zero);
    expect(extended.computeMetrics().single.length, closeTo(30.455845, .001));
    expect(extended.getBounds(), const ui.Rect.fromLTRB(1, 2, 22, 24));
  });
}
