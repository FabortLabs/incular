import 'dart:ui' as ui;
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('path Boolean operands use their own fill types', () {
    const outer = ui.Rect.fromLTRB(4, 4, 44, 44);
    const inner = ui.Rect.fromLTRB(14, 14, 34, 34);
    final first = ui.Path()..addRect(outer)..addRect(inner);
    final second = ui.Path()
      ..fillType = ui.PathFillType.evenOdd
      ..addRect(outer)
      ..addRect(inner);
    const center = ui.Offset(24, 24);
    const shell = ui.Offset(10, 24);
    expect(first.contains(center), isTrue);
    expect(second.contains(center), isFalse);
    expect(first.contains(shell), isTrue);
    expect(second.contains(shell), isTrue);

    for (final (op, inCenter, onShell) in [
      (ui.PathOperation.difference, true, false),
      (ui.PathOperation.reverseDifference, false, false),
      (ui.PathOperation.intersect, false, true),
      (ui.PathOperation.union, true, true),
      (ui.PathOperation.xor, true, false),
    ]) {
      final result = ui.Path.combine(op, first, second);
      expect(result.contains(center), inCenter, reason: '$op center');
      expect(result.contains(shell), onShell, reason: '$op shell');
    }
  });

  test('disjoint difference removes seams already inside its subject', () async {
    final subject = ui.Path()
      ..addRect(const ui.Rect.fromLTRB(4, 4, 32, 28))
      ..addRect(const ui.Rect.fromLTRB(20, 4, 48, 28));
    final clip = ui.Path()..addRect(const ui.Rect.fromLTRB(52, 4, 60, 28));
    final result = ui.Path.combine(ui.PathOperation.difference, subject, clip);
    expect(result.computeMetrics(forceClosed: true).length, 1);
    expect(result.contains(const ui.Offset(26, 16)), isTrue);
    expect(result.contains(const ui.Offset(56, 16)), isFalse);

    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder);
    canvas.drawPath(
      result,
      ui.Paint()
        ..color = const ui.Color(0xffffffff)
        ..style = ui.PaintingStyle.stroke
        ..strokeWidth = 2,
    );
    final picture = recorder.endRecording();
    final image = await picture.toImage(64, 32);
    final bytes = (await image.toByteData())!;
    int alpha(int x, int y) => bytes.getUint8((y * 64 + x) * 4 + 3);
    expect(alpha(4, 16), 255);
    expect(alpha(20, 16), 0);
    expect(alpha(32, 16), 0);
    image.dispose();
    picture.dispose();
  });
}
