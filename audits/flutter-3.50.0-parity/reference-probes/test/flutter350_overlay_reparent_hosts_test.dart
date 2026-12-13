import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a live portal moves its layout and hit target between two retained overlays',
    (tester) async {
      final portalKey = GlobalKey();
      final anchorKey = GlobalKey();
      final firstHost = GlobalKey();
      final secondHost = GlobalKey();
      const popupKey = ValueKey<String>('popup');
      final controller = OverlayPortalController()..show();
      final firstSize = ValueNotifier(100.0);
      final secondSize = ValueNotifier(160.0);
      final seen = <Size>[];
      var inSecond = false;
      var down = 0;
      final portal = OverlayPortal.overlayChildLayoutBuilder(
        key: portalKey,
        controller: controller,
        child: SizedBox.square(key: anchorKey, dimension: 20),
        overlayChildBuilder: (_, info) {
          seen.add(info.overlaySize);
          return Stack(
            children: [
              Positioned(
                right: 10,
                bottom: 10,
                child: Listener(
                  key: popupKey,
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: (_) => down++,
                  child: const SizedBox(width: 24, height: 20),
                ),
              ),
            ],
          );
        },
      );
      final a = OverlayEntry(
        builder: (_) =>
            Center(child: inSecond ? const SizedBox.shrink() : portal),
      );
      final b = OverlayEntry(
        builder: (_) =>
            Center(child: inSecond ? portal : const SizedBox.shrink()),
      );
      addTearDown(() {
        a.remove();
        a.dispose();
        b.remove();
        b.dispose();
        firstSize.dispose();
        secondSize.dispose();
      });
      Widget host(
        GlobalKey key,
        OverlayEntry entry,
        ValueNotifier<double> size,
      ) {
        return ValueListenableBuilder(
          valueListenable: size,
          child: Overlay(key: key, initialEntries: [entry]),
          builder: (_, side, child) =>
              SizedBox.square(dimension: side, child: child),
        );
      }

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(
            children: [
              Positioned(
                left: 10,
                top: 20,
                child: host(firstHost, a, firstSize),
              ),
              Positioned(
                left: 260,
                top: 30,
                child: host(secondHost, b, secondSize),
              ),
            ],
          ),
        ),
      );

      expect(seen, [const Size.square(100)]);
      final anchor = anchorKey.currentContext!.findRenderObject();
      final first = firstHost.currentContext!.findRenderObject();
      final second = secondHost.currentContext!.findRenderObject();
      expect(find.byKey(popupKey), findsOneWidget);
      await tester.tapAt(const Offset(88, 100));
      expect(down, 1);

      inSecond = true;
      a.markNeedsBuild();
      b.markNeedsBuild();
      await tester.pump();
      expect(anchorKey.currentContext!.findRenderObject(), same(anchor));
      expect(firstHost.currentContext!.findRenderObject(), same(first));
      expect(secondHost.currentContext!.findRenderObject(), same(second));
      expect(find.byKey(popupKey), findsOneWidget);
      expect(controller.isShowing, isTrue);
      expect(seen, [const Size.square(100), const Size.square(160)]);
      await tester.tapAt(const Offset(88, 100));
      expect(down, 1);
      await tester.tapAt(const Offset(398, 170));
      expect(down, 2);

      firstSize.value = 130;
      await tester.pump();
      expect(seen, [const Size.square(100), const Size.square(160)]);
      secondSize.value = 190;
      await tester.pump();
      expect(seen, [
        const Size.square(100),
        const Size.square(160),
        const Size.square(190),
      ]);
      await tester.tapAt(const Offset(398, 170));
      expect(down, 2);
      await tester.tapAt(const Offset(428, 200));
      expect(down, 3);
    },
  );
}
