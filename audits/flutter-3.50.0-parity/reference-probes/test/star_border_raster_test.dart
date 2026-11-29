import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const red = Color(0xffff0000);
const redLine = BorderSide(color: red);
const redThick = BorderSide(color: red, width: 10);
const redCenter = BorderSide(color: red, strokeAlign: BorderSide.strokeAlignCenter);
const redOutside = BorderSide(color: red, strokeAlign: BorderSide.strokeAlignOutside);

const cases = <StarBorder>[
  StarBorder(),
  StarBorder.polygon(),
  StarBorder(points: 6),
  StarBorder(points: 2),
  StarBorder(innerRadiusRatio: 0),
  StarBorder(innerRadiusRatio: 0.2),
  StarBorder(innerRadiusRatio: 0.7),
  StarBorder(pointRounding: 0.2),
  StarBorder(pointRounding: 0.7),
  StarBorder(pointRounding: 1),
  StarBorder(valleyRounding: 0.2),
  StarBorder(valleyRounding: 0.7),
  StarBorder(valleyRounding: 1),
  StarBorder(squash: 0.2),
  StarBorder(squash: 0.7),
  StarBorder(squash: 1),
  StarBorder(rotation: 27),
  StarBorder(rotation: 270),
  StarBorder(rotation: 360),
  StarBorder(side: BorderSide(style: BorderStyle.none)),
  StarBorder(side: redLine),
  StarBorder(side: redThick),
  StarBorder(side: redCenter),
  StarBorder(side: redOutside),
  StarBorder.polygon(sides: 6),
  StarBorder.polygon(sides: 2),
  StarBorder.polygon(pointRounding: 0.2),
  StarBorder.polygon(pointRounding: 0.7),
  StarBorder.polygon(pointRounding: 1),
  StarBorder.polygon(squash: 0.2),
  StarBorder.polygon(squash: 0.7),
  StarBorder.polygon(squash: 1),
  StarBorder.polygon(rotation: 27),
  StarBorder.polygon(rotation: 270),
  StarBorder.polygon(rotation: 360),
  StarBorder.polygon(side: BorderSide(style: BorderStyle.none)),
  StarBorder.polygon(side: redLine),
  StarBorder.polygon(side: redThick),
  StarBorder.polygon(side: redCenter),
  StarBorder.polygon(side: redOutside),
];

// Each byte preserves the facts the native comparison needs: strict
// clear/black/red; a clear pixel near a miter fringe; and two thresholds
// for narrow red strokes. The reference is generated from real pixels.
Uint8List coverageMask(Uint8List rgba, int width, int height) {
  final kinds = Uint8List(width * height);
  final mask = Uint8List(kinds.length);
  for (var i = 0; i < kinds.length; i++) {
    final red = rgba[4 * i];
    final green = rgba[4 * i + 1];
    final blue = rgba[4 * i + 2];
    final alpha = rgba[4 * i + 3];
    kinds[i] = switch ((red, green, blue, alpha)) {
      (0, 0, 0, 0) => 1,
      (0, 0, 0, 255) => 2,
      (255, 0, 0, 255) => 3,
      _ => 0,
    };
    final redCoverage = red * alpha;
    mask[i] = (redCoverage >= 40 * 255 ? 8 : 0) | (redCoverage >= 96 * 255 ? 16 : 0);
  }
  bool uniform(int x, int y, int kind, int radius) {
    for (
      var yy = (y - radius).clamp(0, height - 1);
      yy <= (y + radius).clamp(0, height - 1);
      yy++
    ) {
      for (
        var xx = (x - radius).clamp(0, width - 1);
        xx <= (x + radius).clamp(0, width - 1);
        xx++
      ) {
        if (kinds[yy * width + xx] != kind) {
          return false;
        }
      }
    }
    return true;
  }

  for (var y = 0; y < height; y++) {
    for (var x = 0; x < width; x++) {
      final i = y * width + x;
      final kind = kinds[i];
      if (kind != 0 && uniform(x, y, kind, 1)) {
        mask[i] |= kind == 1 && !uniform(x, y, kind, 2) ? 4 : kind;
      }
    }
  }
  return mask;
}

Future<void> capture(
  WidgetTester tester,
  Iterable<ShapeBorder> shapes,
  String output, {
  double pixelRatio = 1,
}) async {
  final key = GlobalKey();
  final archive = BytesBuilder();
  for (final shape in shapes) {
    await tester.pumpWidget(
      RepaintBoundary(
        key: key,
        child: Container(
          alignment: Alignment.center,
          width: 200,
          height: 100,
          decoration: ShapeDecoration(color: const Color(0xff000000), shape: shape),
        ),
      ),
    );
    final render = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
    final size = tester.getSize(find.byType(Container));
    final frame = (await tester.runAsync(() async {
      final image = await render.toImage(pixelRatio: pixelRatio);
      try {
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        final mask = coverageMask(
          bytes.buffer.asUint8List(bytes.offsetInBytes, bytes.lengthInBytes),
          image.width,
          image.height,
        );
        final packed = ZLibEncoder(level: 9).convert(mask);
        final header = ByteData(12)
          ..setUint32(0, image.width, Endian.little)
          ..setUint32(4, image.height, Endian.little)
          ..setUint32(8, packed.length, Endian.little);
        return (header.buffer.asUint8List(), packed);
      } finally {
        image.dispose();
      }
    }))!;
    archive
      ..add(frame.$1)
      ..add(frame.$2);
    expect(size, render.size);
  }

  File(output).writeAsBytesSync(archive.takeBytes());
}

Iterable<ShapeBorder> morphCases() sync* {
  const star = StarBorder();
  const otherShapes = <ShapeBorder>[
    StarBorder(
      points: 6,
      pointRounding: 0.5,
      valleyRounding: 0.5,
      innerRadiusRatio: 0.5,
      rotation: 90,
    ),
    CircleBorder(),
    CircleBorder(eccentricity: 0.6),
    RoundedRectangleBorder(),
    RoundedRectangleBorder(
      borderRadius: BorderRadius.only(
        bottomLeft: Radius.circular(10),
        bottomRight: Radius.circular(10),
      ),
    ),
    StadiumBorder(),
  ];
  for (final other in otherShapes) {
    for (final reverse in [false, true]) {
      for (final t in [0.2, 0.7, 1.0]) {
        yield (reverse ? star.lerpFrom(other, t) : star.lerpTo(other, t))!;
      }
    }
  }
}

void main() {
  testWidgets('Captures the original star and polygon parameter scenes', (tester) async {
    await capture(tester, cases, 'star-border-parameter-coverage.zlib');
  });
  testWidgets('Captures both timelines of the original star animation scenes', (tester) async {
    await capture(
      tester,
      morphCases(),
      'star-border-morph-coverage.zlib',
      pixelRatio: tester.view.devicePixelRatio,
    );
  });
}
