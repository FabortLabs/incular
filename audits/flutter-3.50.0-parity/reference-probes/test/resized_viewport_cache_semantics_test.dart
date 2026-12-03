import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'resizing a viewport refreshes its live cached semantics window',
    (WidgetTester tester) async {
      final SemanticsHandle handle = tester.ensureSemantics();
      try {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(800, 600);
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final ViewportOffset offset = ViewportOffset.zero();

        Widget label(String text) => Semantics(
          label: text,
          container: true,
          child: const SizedBox(width: 200, height: 20),
        );
        final Widget children = Column(
          children: <Widget>[
            label('visible'),
            const SizedBox(height: 800),
            label('pixel default'),
            const SizedBox(height: 35),
            label('factor only'),
          ],
        );
        Widget scene(ScrollCacheExtent? cache) => Directionality(
          textDirection: TextDirection.ltr,
          child: Viewport(
            offset: offset,
            scrollCacheExtent: cache,
            slivers: <Widget>[SliverToBoxAdapter(child: children)],
          ),
        );
        Rect? clip() => tester
            .renderObject<RenderViewport>(find.byType(Viewport))
            .describeSemanticsClip(null);
        Map<String, int> labels() {
          final SemanticsNode root = tester
              .binding
              .renderViews
              .single
              .owner!
              .semanticsOwner!
              .rootSemanticsNode!;
          final Map<String, int> found = <String, int>{};
          bool gather(SemanticsNode node) {
            found[node.getSemanticsData().label] = node.id;
            node.visitChildren(gather);
            return true;
          }

          gather(root);
          return found;
        }

        await tester.pumpWidget(scene(null));
        final int visibleId = labels()['visible']!;
        expect(clip(), const Rect.fromLTRB(0, -250, 800, 850));
        expect(labels().containsKey('pixel default'), isTrue);
        expect(labels().containsKey('factor only'), isFalse);

        await tester.pumpWidget(scene(const ScrollCacheExtent.viewport(0.5)));
        expect(clip(), const Rect.fromLTRB(0, -300, 800, 900));
        expect(labels().containsKey('pixel default'), isTrue);
        expect(labels().containsKey('factor only'), isTrue);

        tester.view.physicalSize = const Size(800, 400);
        await tester.pump();
        expect(clip(), const Rect.fromLTRB(0, -200, 800, 600));
        expect(labels().containsKey('pixel default'), isFalse);
        expect(labels().containsKey('factor only'), isFalse);
        expect(labels()['visible'], visibleId);

        tester.view.physicalSize = const Size(800, 600);
        await tester.pumpWidget(scene(null));
        expect(clip(), const Rect.fromLTRB(0, -250, 800, 850));
        expect(labels().containsKey('pixel default'), isTrue);
        expect(labels().containsKey('factor only'), isFalse);
        expect(labels()['visible'], visibleId);
      } finally {
        handle.dispose();
      }
    },
  );
}
