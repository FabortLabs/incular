import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A covered maintained entry can still provide the overlay size', (
    WidgetTester tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final key = GlobalKey<OverlayState>();
    final taps = <String>[];
    const bottomKey = ValueKey<String>('bottom render');
    final bottom = OverlayEntry(
      maintainState: true,
      canSizeOverlay: true,
      builder: (BuildContext context) => SizedBox(
        width: 123,
        height: 456,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => taps.add('bottom'),
          child: const Center(child: Text('bottom')),
        ),
        key: bottomKey,
      ),
    );
    final top = OverlayEntry(
      opaque: true,
      builder: (BuildContext context) => Positioned(
        left: 0,
        top: 0,
        width: 40,
        height: 40,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => taps.add('top'),
          child: const Text('top'),
        ),
      ),
    );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: UnconstrainedBox(
          child: ConstrainedBox(
            constraints: BoxConstraints.loose(const Size(800, 600)),
            child: Overlay(
              key: key,
              alwaysSizeToContent: true,
              initialEntries: <OverlayEntry>[bottom],
            ),
          ),
        ),
      ),
    );
    addTearDown(() {
      top.remove();
      top.dispose();
      bottom.remove();
      bottom.dispose();
    });
    final Element original = tester.element(find.byKey(bottomKey));
    final Finder host = find.byKey(key);
    expect(tester.getSize(host), const Size(123, 456));
    key.currentState!.insert(top);
    await tester.pump();
    expect(tester.getSize(host), const Size(123, 456));
    expect(tester.element(find.byKey(bottomKey, skipOffstage: false)), same(original));
    expect(find.bySemanticsLabel('bottom'), findsNothing);
    expect(find.bySemanticsLabel('top'), findsOneWidget);
    final Offset origin = tester.getTopLeft(host);
    await tester.tapAt(origin + const Offset(70, 75));
    expect(taps, isEmpty);
    await tester.tapAt(origin + const Offset(10, 10));
    expect(taps, <String>['top']);
    semantics.dispose();
  });

  testWidgets('A covered unmaintained entry cannot provide the overlay size', (
    WidgetTester tester,
  ) async {
    final bottom = OverlayEntry(
      canSizeOverlay: true,
      builder: (_) => const SizedBox(width: 123, height: 456),
    );
    final top = OverlayEntry(opaque: true, builder: (_) => const SizedBox.square(dimension: 40));
    addTearDown(() {
      top.remove();
      top.dispose();
      bottom.remove();
      bottom.dispose();
    });
    final errors = <FlutterErrorDetails>[];
    final FlutterExceptionHandler? originalHandler = FlutterError.onError;
    try {
      FlutterError.onError = errors.add;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(alwaysSizeToContent: true, initialEntries: <OverlayEntry>[bottom, top]),
        ),
      );
    } finally {
      FlutterError.onError = originalHandler;
    }
    expect(
      errors.any(
        (FlutterErrorDetails details) => details
            .toString()
            .replaceAll(RegExp(r'\s+'), ' ')
            .contains(
              'Overlay was asked to size itself to content but does not have a suitable child.',
            ),
      ),
      isTrue,
    );
  });
}
