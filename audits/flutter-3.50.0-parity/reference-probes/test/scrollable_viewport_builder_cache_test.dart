import 'package:flutter/rendering.dart' show ViewportOffset;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final supplied in [true, false]) {
    testWidgets(
      'a viewport builder uses the ${supplied ? 'explicit' : 'implicit'} scroll position',
      (tester) async {
        final suppliedController = supplied ? ScrollController() : null;
        addTearDown(() => suppliedController?.dispose());
        late ViewportOffset position;
        const viewKey = ValueKey('viewport');
        const firstKey = ValueKey(0);
        const secondKey = ValueKey(1);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox.square(
                dimension: 100,
                child: Scrollable(
                  controller: suppliedController,
                  viewportBuilder: (context, offset) {
                    position = offset;
                    return Viewport(
                      key: viewKey,
                      offset: offset,
                      slivers: [
                        SliverList.builder(
                          itemCount: 20,
                          itemBuilder: (context, index) => SizedBox(
                            key: ValueKey(index),
                            height: 40,
                            child: const ColoredBox(color: Color(0xffffffff)),
                          ),
                        ),
                      ],
                    );
                  },
                ),
              ),
            ),
          ),
        );
        if (suppliedController != null) {
          expect(identical(position, suppliedController.position), isTrue);
        }
        final viewTop = tester.getTopLeft(find.byKey(viewKey)).dy;
        final first = find.byKey(firstKey, skipOffstage: false);
        final second = find.byKey(secondKey, skipOffstage: false);
        final firstElement = tester.element(first);
        final secondElement = tester.element(second);
        expect(tester.getTopLeft(first).dy - viewTop, 0);
        position.jumpTo(40);
        await tester.pump();
        expect(position.pixels, 40);
        expect(tester.element(first), same(firstElement));
        expect(tester.element(second), same(secondElement));
        expect(tester.getTopLeft(first).dy - viewTop, -40);
        expect(tester.getTopLeft(second).dy - viewTop, 0);
        position.jumpTo(400);
        await tester.pump();
        expect(position.pixels, 400);
        expect(first, findsNothing);
        expect(second, findsNothing);
      },
    );
  }
}
