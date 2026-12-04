import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An image filter moves pixels, not the hit and semantics box', (
    tester,
  ) async {
    final active = ValueNotifier(true);
    addTearDown(active.dispose);
    final filter = ui.ImageFilter.matrix(
      Matrix4.translationValues(24, 0, 0).storage,
    );
    const key = ValueKey('filter contact target');
    var taps = 0;
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: ValueListenableBuilder<bool>(
            valueListenable: active,
            builder: (_, enabled, _) => ImageFiltered(
              enabled: enabled,
              imageFilter: filter,
              child: Semantics(
                key: key,
                container: true,
                label: 'filter contact',
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => taps++,
                  child: const SizedBox(
                    width: 20,
                    height: 15,
                    child: ColoredBox(color: Color(0xffff0000)),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final target = tester.renderObject(find.byKey(key));
    final node = tester.getSemantics(find.byKey(key));
    final semanticsId = node.id;
    for (final enabled in [true, false, true]) {
      active.value = enabled;
      await tester.pump();
      expect(tester.renderObject(find.byKey(key)), same(target));
      expect(tester.getTopLeft(find.byKey(key)), Offset.zero);
      expect(tester.getSize(find.byKey(key)), const Size(20, 15));
      final current = tester.getSemantics(find.byKey(key));
      expect(current.id, semanticsId);
      expect(current.rect, const Rect.fromLTWH(0, 0, 20, 15));
      final before = taps;
      await tester.tapAt(const Offset(5, 5));
      expect(taps, before + 1);
      await tester.tapAt(const Offset(29, 5));
      expect(taps, before + 1);
    }
  });
}
