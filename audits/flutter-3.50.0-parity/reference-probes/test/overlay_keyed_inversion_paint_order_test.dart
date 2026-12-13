import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Marker extends SingleChildRenderObjectWidget {
  _Marker(this.id, this.record, void Function(int) hit)
    : super(
        child: id == 2 || id == 3
            ? Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => hit(id),
                child: const SizedBox.square(dimension: 20),
              )
            : const SizedBox.square(dimension: 20),
      );

  final int id;
  final void Function(int) record;

  @override
  _RenderMarker createRenderObject(BuildContext context) =>
      _RenderMarker(() => record(id));

  @override
  void updateRenderObject(BuildContext context, _RenderMarker renderObject) {
    renderObject.onPaint = () => record(id);
  }
}

class _RenderMarker extends RenderProxyBox {
  _RenderMarker(this.onPaint);
  VoidCallback onPaint;

  @override
  void paint(PaintingContext context, Offset offset) {
    onPaint();
    super.paint(context, offset);
  }
}

void main() {
  testWidgets(
    'inverting nested keyed portals reorders distinct paint markers',
    (tester) async {
      final controllers = List.generate(
        4,
        (_) => OverlayPortalController()..show(),
      );
      final keys = List.generate(2, (_) => GlobalKey());
      final paint = <int>[];
      final hits = <int>[];
      final marks = List.generate(
        4,
        (index) => _Marker(index + 1, paint.add, hits.add),
      );
      Offset overlap() {
        final a = tester.getRect(find.byWidget(marks[1]));
        final b = tester.getRect(find.byWidget(marks[2]));
        expect(a.overlaps(b), isTrue);
        return a.intersect(b).center;
      }

      late StateSetter rebuild;
      var swapped = false;
      OverlayPortal leading() => OverlayPortal(
        controller: controllers[0],
        overlayChildBuilder: (_) => marks[0],
      );
      OverlayPortal trailing() => OverlayPortal(
        controller: controllers[3],
        overlayChildBuilder: (_) => marks[3],
      );
      OverlayPortal nested() => OverlayPortal(
        key: keys[swapped ? 1 : 0],
        controller: controllers[swapped ? 2 : 1],
        overlayChildBuilder: (_) => OverlayPortal(
          key: keys[swapped ? 0 : 1],
          controller: controllers[swapped ? 1 : 2],
          overlayChildBuilder: (_) => marks[2],
          child: marks[1],
        ),
      );
      final entry = OverlayEntry(
        builder: (context) => StatefulBuilder(
          builder: (context, setter) {
            rebuild = setter;
            return Column(children: [leading(), nested(), trailing()]);
          },
        ),
      );
      addTearDown(() {
        entry.remove();
        entry.dispose();
      });
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(initialEntries: [entry]),
        ),
      );
      final before = keys.map((key) => key.currentContext).toList();
      expect(paint, [1, 2, 3, 4]);
      await tester.tapAt(overlap());
      expect(hits, [3]);
      paint.clear();
      rebuild(() {
        swapped = true;
      });
      await tester.pump();
      final after = keys.map((key) => key.currentContext).toList();
      expect(after, before, reason: 'both nested elements should be retained');
      expect(paint, [1, 3, 2, 4]);
      await tester.tapAt(overlap());
      expect(hits, [3, 2]);
    },
  );
}
