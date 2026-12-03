import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final directional in [false, true]) {
    testWidgets(
      'a decoration change does not replace or blur a tapped editor (directional: $directional)',
      (tester) async {
        final focus = FocusNode();
        final text = TextEditingController(text: 'a');
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        const field = ValueKey<String>('editor');

        Widget scene(bool alternate, DecorationPosition position) =>
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 180,
                  height: 40,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: const Color(0x80FF0000),
                      shape: alternate && !directional
                          ? BoxShape.circle
                          : BoxShape.rectangle,
                      borderRadius: alternate && directional
                          ? const BorderRadiusDirectional.only(
                              topStart: Radius.circular(16),
                            )
                          : null,
                    ),
                    position: position,
                    child: EditableText(
                      key: field,
                      controller: text,
                      focusNode: focus,
                      style: const TextStyle(
                        color: Color(0xFF000000),
                        fontSize: 14,
                      ),
                      cursorColor: const Color(0xFF000000),
                      backgroundCursorColor: const Color(0xFFFFFFFF),
                    ),
                  ),
                ),
              ),
            );
        await tester.pumpWidget(scene(false, DecorationPosition.background));
        final element = tester.element(find.byKey(field));
        await tester.tap(find.byKey(field));
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
        for (final (alternate, position, next) in [
          (true, DecorationPosition.foreground, 'ab'),
          (false, DecorationPosition.background, 'abc'),
        ]) {
          await tester.pumpWidget(scene(alternate, position));
          expect(tester.element(find.byKey(field)), same(element));
          expect(focus.hasPrimaryFocus, isTrue);
          tester.testTextInput.enterText(next);
          await tester.pump();
          expect(text.text, next);
        }
      },
    );
  }

  testWidgets(
    'decoration does not contribute to dry or real content geometry',
    (tester) async {
      const marker = ValueKey<String>('decoration');
      const bounds = BoxConstraints(
        minWidth: 12,
        maxWidth: 80,
        minHeight: 10,
        maxHeight: 60,
      );
      const childSize = Size(41, 24);
      final expected = [
        (false, bounds.smallest, Size.zero),
        (true, childSize, childSize),
        (false, bounds.smallest, Size.zero),
      ];
      RenderBox? original;
      for (final (hasChild, size, intrinsic) in expected) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: DecoratedBox(
                key: marker,
                decoration: const BoxDecoration(
                  color: Color(0xFFFF0000),
                  shape: BoxShape.circle,
                ),
                child: hasChild ? const SizedBox(width: 41, height: 24) : null,
              ),
            ),
          ),
        );
        final box = tester.renderObject<RenderBox>(find.byKey(marker));
        original ??= box;
        expect(box, same(original));
        expect(box.size, size);
        expect(box.getDryLayout(bounds), size);
        expect(box.getMaxIntrinsicWidth(60), intrinsic.width);
        expect(box.getMinIntrinsicHeight(80), intrinsic.height);
      }
    },
  );
}
