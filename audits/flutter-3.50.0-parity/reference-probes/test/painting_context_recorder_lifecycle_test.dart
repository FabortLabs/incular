import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class _Context extends PaintingContext {
  _Context(ContainerLayer container) : super(container, Rect.zero);

  void finish() => stopRecordingIfNeeded();
}

void main() {
  testWidgets('recorder and canvas share one lazy zero-bounds picture', (tester) async {
    final container = ContainerLayer();
    final context = _Context(container);
    expect(container.firstChild, isNull);
    final recorder = context.recorder;
    expect(recorder.isRecording, isTrue);
    final layer = container.firstChild! as PictureLayer;
    expect(layer.canvasBounds, Rect.zero);
    expect(layer.picture, isNull);

    final canvas = context.canvas;
    expect(context.canvas, same(canvas));
    expect(context.recorder, same(recorder));
    expect(container.lastChild, same(layer));

    context.finish();
    expect(recorder.isRecording, isFalse);
    expect(layer.picture, isNotNull);
    expect(container.lastChild, same(layer));
    context.finish();
    expect(container.lastChild, same(layer));

    final next = context.recorder;
    expect(next, isNot(same(recorder)));
    expect(next.isRecording, isTrue);
    expect(container.lastChild, isNot(same(layer)));
    context.finish();
    expect(next.isRecording, isFalse);
  });
}
