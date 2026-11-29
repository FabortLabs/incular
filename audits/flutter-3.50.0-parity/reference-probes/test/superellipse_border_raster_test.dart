import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const compactRadii = <BorderRadius>[
  BorderRadius.zero,
  BorderRadius.all(Radius.circular(36)),
  BorderRadius.all(Radius.elliptical(20, 50)),
  BorderRadius.all(Radius.circular(600)),
  BorderRadius.only(
    topLeft: Radius.elliptical(1000, 1000),
    topRight: Radius.elliptical(0, 1000),
    bottomRight: Radius.elliptical(800, 1000),
    bottomLeft: Radius.elliptical(100, 500),
  ),
  BorderRadius.only(topLeft: Radius.circular(16), topRight: Radius.circular(16)),
];

const fill = Color.fromARGB(255, 120, 120, 120);
const red = Color.fromARGB(255, 255, 0, 0);

Widget compact(Key key, BorderRadius radii) => Center(
  child: RepaintBoundary(
    key: key,
    child: Container(
      height: 300,
      width: 120,
      decoration: ShapeDecoration(
        color: fill,
        shape: RoundedSuperellipseBorder(
          side: const BorderSide(color: red, width: 4),
          borderRadius: radii,
        ),
      ),
    ),
  ),
);

Widget long(Key key) => RepaintBoundary(
  key: key,
  child: ClipRect(
    child: OverflowBox(
      maxWidth: double.infinity,
      maxHeight: double.infinity,
      alignment: Alignment.topRight,
      child: Center(
        child: Padding(
          padding: const EdgeInsets.all(50),
          child: Container(
            width: 1e5,
            height: 500,
            decoration: const ShapeDecoration(
              color: fill,
              shape: RoundedSuperellipseBorder(
                side: BorderSide(color: red),
                borderRadius: BorderRadius.only(
                  topRight: Radius.circular(100),
                  bottomRight: Radius.circular(30),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  ),
);

void main() {
  testWidgets('captures real pixels from the seven rounded superellipse scenes', (tester) async {
    final key = GlobalKey();
    final archive = BytesBuilder();
    final scenes = [for (final radii in compactRadii) compact(key, radii), long(key)];
    for (var i = 0; i < scenes.length; i++) {
      await tester.pumpWidget(scenes[i]);
      final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
      final frame = (await tester.runAsync(() async {
        final image = await boundary.toImage();
        try {
          expect((image.width, image.height), i < compactRadii.length ? (120, 300) : (800, 600));
          final raw = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
          final pixels = raw.buffer.asUint8List(raw.offsetInBytes, raw.lengthInBytes);
          final packed = ZLibEncoder(level: 9).convert(pixels);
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
    }
    File('superellipse-border-rgba.zlib').writeAsBytesSync(archive.takeBytes());
  });
}
