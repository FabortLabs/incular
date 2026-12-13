import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('root overlay selection stops at a lookup boundary', (
    tester,
  ) async {
    for (final bounded in [false, true]) {
      final controller = OverlayPortalController();
      final entries = <OverlayEntry>[];
      (EdgeInsets, EdgeInsets, EdgeInsets, Size, TextDirection)? observed;
      MediaQueryData data(
        double padding,
        double bottom,
        double viewPadding,
        double width,
      ) => MediaQueryData(
        padding: EdgeInsets.all(padding),
        viewInsets: EdgeInsets.only(bottom: bottom),
        viewPadding: EdgeInsets.all(viewPadding),
        size: Size(width, 200),
      );
      Overlay overlay(Widget child) {
        final entry = OverlayEntry(builder: (_) => child);
        entries.add(entry);
        return Overlay(initialEntries: [entry]);
      }

      final anchor = MediaQuery(
        data: data(3, 7, 8, 100),
        child: Directionality(
          textDirection: TextDirection.rtl,
          child: OverlayPortal(
            controller: controller,
            overlayLocation: OverlayChildLocation.rootOverlay,
            overlayChildBuilder: (context) {
              observed = (
                MediaQuery.paddingOf(context),
                MediaQuery.viewInsetsOf(context),
                MediaQuery.viewPaddingOf(context),
                MediaQuery.sizeOf(context),
                Directionality.of(context),
              );
              return const SizedBox.square(dimension: 40);
            },
            child: const SizedBox.shrink(),
          ),
        ),
      );
      final inner = MediaQuery(
        data: data(20, 45, 70, 400),
        child: overlay(anchor),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: data(10, 30, 50, 800),
            child: overlay(bounded ? LookupBoundary(child: inner) : inner),
          ),
        ),
      );
      expect(observed, isNull);
      controller.show();
      await tester.pump();
      expect(observed, (
        EdgeInsets.all(bounded ? 20 : 10),
        EdgeInsets.only(bottom: bounded ? 45 : 30),
        EdgeInsets.all(bounded ? 70 : 50),
        const Size(100, 200),
        TextDirection.rtl,
      ));
      for (final entry in entries) {
        entry.remove();
        entry.dispose();
      }
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });
}
