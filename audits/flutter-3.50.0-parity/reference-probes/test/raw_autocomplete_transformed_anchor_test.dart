import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const fieldKey = ValueKey<String>('field');
const optionKey = ValueKey<String>('option');

void main() {
  for (final rotation in [false, true]) {
    testWidgets('autocomplete maps the popup through the field paint transform: $rotation', (
      tester,
    ) async {
      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);

      final child = SizedBox(
        width: 200,
        child: RawAutocomplete<String>(
          textEditingController: controller,
          focusNode: focus,
          optionsBuilder: (_) => ['alpha'],
          fieldViewBuilder: (_, controller, focus, _) => EditableText(
            key: fieldKey,
            controller: controller,
            focusNode: focus,
            style: const TextStyle(),
            cursorColor: const Color(0xff0000ff),
            backgroundCursorColor: const Color(0xff000000),
          ),
          optionsViewBuilder: (_, select, values) => GestureDetector(
            key: optionKey,
            behavior: HitTestBehavior.opaque,
            onTap: () => select(values.single),
            child: const SizedBox(width: 30, height: 20),
          ),
        ),
      );
      await tester.pumpWidget(
        Localizations(
          locale: const Locale('en', 'US'),
          delegates: const [DefaultWidgetsLocalizations.delegate],
          child: MediaQuery(
            data: MediaQueryData.fromView(tester.view),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Overlay(
                initialEntries: [
                  OverlayEntry(
                    builder: (_) => Center(
                      child: rotation
                          ? Transform.rotate(angle: math.pi / 2, child: child)
                          : Transform.scale(scale: 2, child: child),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(fieldKey));
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      final field = tester.renderObject<RenderBox>(find.byKey(fieldKey));
      final option = tester.renderObject<RenderBox>(find.byKey(optionKey));
      expect(option.size, const Size(30, 20));
      for (final point in [Offset.zero, const Offset(30, 0), const Offset(0, 20)]) {
        expect(
          option.localToGlobal(point),
          offsetMoreOrLessEquals(field.localToGlobal(point + Offset(0, field.size.height))),
        );
      }
      await tester.tapAt(option.localToGlobal(option.size.center(Offset.zero)));
      await tester.pump();
      expect(controller.text, 'alpha');
      expect(find.byKey(optionKey), findsNothing);
    });
  }
}
