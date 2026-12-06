import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart'
    show ClipRSuperellipseLayer, RenderClipRSuperellipse, RenderProxyBox;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecordingStadium extends StadiumBorder {
  _RecordingStadium(this.bounds);

  final List<Rect> bounds;

  @override
  Path getOuterPath(Rect rect, {TextDirection? textDirection}) {
    bounds.add(rect);
    return super.getOuterPath(rect, textDirection: textDirection);
  }
}

void main() {
  testWidgets(
    'Clip widgets retain their render object as a child comes and goes',
    (WidgetTester tester) async {
      for (final kind in [ClipRect, ClipRRect, ClipPath]) {
        RenderProxyBox? retained;
        for (final hasChild in [false, true, false, true]) {
          final child = hasChild
              ? const ColoredBox(color: Color(0xffffffff))
              : null;
          final Widget clip = kind == ClipRect
              ? ClipRect(child: child)
              : kind == ClipRRect
              ? ClipRRect(child: child)
              : ClipPath(child: child);
          await tester.pumpWidget(
            Center(child: SizedBox.square(dimension: 40, child: clip)),
          );
          final render = tester.renderObject<RenderProxyBox>(find.byType(kind));
          retained ??= render;
          expect(render, same(retained));
          expect(render.child != null, hasChild);
        }
      }
    },
  );

  testWidgets('ClipRSuperellipse retains its render object without a child', (
    tester,
  ) async {
    RenderClipRSuperellipse? retained;
    for (final (hasChild, mode) in [
      (false, Clip.antiAlias),
      (true, Clip.antiAlias),
      (false, Clip.hardEdge),
      (true, Clip.none),
      (true, Clip.hardEdge),
    ]) {
      await tester.pumpWidget(
        Center(
          child: SizedBox.square(
            dimension: 40,
            child: ClipRSuperellipse(
              clipBehavior: mode,
              child: hasChild
                  ? const RepaintBoundary(
                      child: ColoredBox(color: Color(0xffffffff)),
                    )
                  : null,
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderClipRSuperellipse>(
        find.byType(ClipRSuperellipse),
      );
      retained ??= render;
      expect(render, same(retained));
      expect(render.size, const Size(40, 40));
      expect(render.child != null, hasChild);
      expect(
        tester.layers.whereType<ClipRSuperellipseLayer>(),
        hasLength(hasChild && mode != Clip.none ? 1 : 0),
      );
    }
  });

  testWidgets('ClipPath.shape uses its child size under loose constraints', (
    WidgetTester tester,
  ) async {
    final bounds = <Rect>[];
    await tester.pumpWidget(
      Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 300, maxHeight: 300),
          child: ClipPath.shape(
            shape: _RecordingStadium(bounds),
            child: const SizedBox(width: 100, height: 40, child: Placeholder()),
          ),
        ),
      ),
    );
    expect(tester.getSize(find.byType(ClipPath)), const Size(100, 40));
    expect(bounds, <Rect>[const Rect.fromLTWH(0, 0, 100, 40)]);
  });
}
