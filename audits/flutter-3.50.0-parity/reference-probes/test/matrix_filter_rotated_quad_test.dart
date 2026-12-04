// Separate the geometry of a rotated texture edge from interior sampling.
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _blue = Color(0xff0000ff);
const _origin = Offset(28, 20);
const _source = Size(152, 88);
const _capture = Size(192, 160);
const _angle = math.pi / 18;

class _Quad extends CustomPainter {
  const _Quad();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.translate(_origin.dx, _origin.dy);
    canvas.rotate(_angle);
    canvas.drawPath(
      Path()..addRect(Offset.zero & _source),
      Paint()..color = _blue,
    );
  }

  @override
  bool shouldRepaint(_Quad oldDelegate) => false;
}

void main() {
  testWidgets('Compare rotated filter coverage to the painted source quad', (
    WidgetTester tester,
  ) async {
    final directory = Platform.environment['INCULAR_ROTATED_QUAD_DIR'];
    expect(directory, isNotNull);
    List<int>? quad;
    for (final (name, quality) in <(String, ui.FilterQuality?)>[
      ('quad', null),
      ('low', ui.FilterQuality.low),
      ('medium', ui.FilterQuality.medium),
    ]) {
      final key = GlobalKey();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox.fromSize(
              size: _capture,
              child: RepaintBoundary(
                key: key,
                child: quality == null
                    ? const CustomPaint(painter: _Quad())
                    : Stack(
                        children: [
                          Positioned(
                            left: _origin.dx,
                            top: _origin.dy,
                            width: _source.width,
                            height: _source.height,
                            child: ImageFiltered(
                              imageFilter: ui.ImageFilter.matrix(
                                Matrix4.rotationZ(_angle).storage,
                                filterQuality: quality,
                              ),
                              child: const ColoredBox(color: _blue),
                            ),
                          ),
                        ],
                      ),
              ),
            ),
          ),
        ),
      );
      await tester.runAsync(() async {
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage();
        try {
          expect((image.width, image.height), (192, 160));
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          expect(data.getUint32((80 * 192 + 80) * 4), 0x0000ffff);
          expect(data.getUint32(0), 0);
          final rgba = data.buffer.asUint8List(
            data.offsetInBytes,
            data.lengthInBytes,
          );
          if (quality == null) {
            quad = rgba;
          } else if (quality == ui.FilterQuality.medium) {
            expect(rgba, orderedEquals(quad!));
          } else {
            // Low and Medium do not use the same edge coverage.
            const edge = (45 * 192 + 174) * 4 + 3;
            expect(quad![edge], 15);
            expect(rgba[edge], 44);
          }
          File('$directory/flutter_$name.rgba').writeAsBytesSync(rgba);
        } finally {
          image.dispose();
        }
      });
    }
  });
}
