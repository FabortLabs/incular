import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Frames extends ImageProvider<_Frames> {
  const _Frames(this.result);
  final Future<ImageInfo> result;

  @override
  Future<_Frames> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture<_Frames>(this);

  @override
  ImageStreamCompleter loadImage(_Frames key, ImageDecoderCallback decode) =>
      OneFrameImageStreamCompleter(result);
}

void main() {
  testWidgets(
    'unhandled target failure replaces the fade with the debug image error',
    (WidgetTester tester) async {
      final ui.Image? raw = await tester.runAsync(() {
        final Completer<ui.Image> result = Completer<ui.Image>();
        ui.decodeImageFromPixels(
          Uint8List.fromList(<int>[255, 0, 0, 255]),
          1,
          1,
          ui.PixelFormat.rgba8888,
          result.complete,
        );
        return result.future;
      });
      expect(raw, isNotNull);
      final Completer<ImageInfo> result = Completer<ImageInfo>();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: FadeInImage(
            placeholder: _Frames(
              SynchronousFuture<ImageInfo>(ImageInfo(image: raw!)),
            ),
            image: _Frames(result.future),
            width: 100,
            height: 100,
          ),
        ),
      );
      expect(
        tester
            .widgetList<RawImage>(find.byType(RawImage))
            .where((RawImage image) => image.image != null),
        hasLength(1),
      );
      final StateError error = StateError('target decode failed');
      result.completeError(error);
      await tester.pump();
      expect(tester.takeException(), same(error));
      await tester.pump();
      expect(find.byType(RawImage), findsNothing);
      expect(find.byType(Placeholder), findsOneWidget);
      expect(find.text('Bad state: target decode failed'), findsOneWidget);
    },
  );
}
