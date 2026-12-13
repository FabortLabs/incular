import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _DesktopBehavior extends ScrollBehavior {
  const _DesktopBehavior();

  @override
  TargetPlatform getPlatform(BuildContext context) => TargetPlatform.linux;
}

void main() {
  testWidgets('Turning off the desktop scrollbar retires its held drag', (
    tester,
  ) async {
    final controller = ScrollController();
    final view = ListView(
      controller: controller,
      children: List<Widget>.filled(
        10,
        const SizedBox(height: 40, child: ColoredBox(color: Color(0xffffffff))),
      ),
    );
    Widget scene(bool shown) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox(
          width: 100,
          height: 100,
          child: ScrollConfiguration(
            behavior: const _DesktopBehavior().copyWith(scrollbars: shown),
            child: view,
          ),
        ),
      ),
    );

    await tester.pumpWidget(scene(true));
    expect(find.byType(RawScrollbar), findsOneWidget);
    controller.jumpTo(100);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 316));

    final pointer = await tester.startGesture(
      tester.getTopRight(find.byType(ListView)) + const Offset(-2, 36),
      kind: PointerDeviceKind.mouse,
    );
    await pointer.moveBy(const Offset(0, 25));
    await tester.pump();
    final dragged = controller.offset;
    expect(dragged, greaterThan(100));

    await tester.pumpWidget(scene(false));
    expect(find.byType(RawScrollbar), findsNothing);
    await pointer.moveBy(const Offset(0, 35));
    await tester.pump();
    expect(controller.offset, dragged);
    await pointer.up();
    await tester.pump();
    expect(controller.offset, dragged);

    await tester.pumpWidget(scene(true));
    expect(find.byType(RawScrollbar), findsOneWidget);
    expect(controller.offset, dragged);
    await tester.pumpWidget(const SizedBox());
    controller.dispose();
  });
}
