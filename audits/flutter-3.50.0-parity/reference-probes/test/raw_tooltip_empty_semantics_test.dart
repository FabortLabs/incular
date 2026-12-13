import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> exercise(WidgetTester tester, String? tooltip) async {
  final anchor = GlobalKey();
  final entry = OverlayEntry(
    builder: (context) => Center(
      child: RawTooltip(
        semanticsTooltip: tooltip,
        tooltipBuilder: (context, animation) => const Text('raw popup'),
        child: SizedBox.square(key: anchor, dimension: 100),
      ),
    ),
  );
  addTearDown(() {
    entry.remove();
    entry.dispose();
  });
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Overlay(initialEntries: [entry]),
    ),
  );
  expect(find.byKey(anchor), findsOneWidget);
  expect(find.text('raw popup'), findsNothing);
  final gesture = await tester.startGesture(tester.getCenter(find.byKey(anchor)));
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pump(const Duration(milliseconds: 200));
  expect(find.byKey(anchor), findsOneWidget);
  expect(find.text('raw popup'), tooltip == null ? findsOneWidget : findsNothing);
  await gesture.up();
}

void main() {
  testWidgets('Explicit empty semantics leaves only the child on long press', (tester) async {
    await exercise(tester, '');
  });

  testWidgets('Null semantics still permits the visual tooltip on long press', (tester) async {
    await exercise(tester, null);
  });
}
