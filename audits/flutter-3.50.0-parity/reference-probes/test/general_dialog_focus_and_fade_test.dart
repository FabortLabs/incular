import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const origin = ValueKey<String>('origin');
const dialog = ValueKey<String>('dialog');

Widget app({Widget home = const SizedBox(key: origin)}) => WidgetsApp(
      color: const Color(0xff000000),
      home: home,
      pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
        settings: settings,
        pageBuilder: (context, _, _) => builder(context),
      ),
    );

void main() {
  testWidgets('General dialog content linearly fades in and out', (tester) async {
    await tester.pumpWidget(app());
    final context = tester.element(find.byKey(origin));
    showGeneralDialog<void>(
      context: context,
      pageBuilder: (_, _, _) => const SizedBox(key: dialog),
    );

    double opacity() {
      final fades = tester.widgetList<FadeTransition>(
        find.ancestor(of: find.byKey(dialog), matching: find.byType(FadeTransition)),
      );
      return fades.fold(1.0, (result, next) => result * next.opacity.value);
    }

    await tester.pump();
    expect(opacity(), 0);
    for (final sample in [.25, .50, .75]) {
      await tester.pump(const Duration(milliseconds: 50));
      expect(opacity(), closeTo(sample, 1e-12));
    }
    await tester.pump(const Duration(milliseconds: 51));
    expect(opacity(), 1);

    Navigator.of(context).pop();
    await tester.pump();
    for (final sample in [.75, .50, .25]) {
      await tester.pump(const Duration(milliseconds: 50));
      expect(opacity(), closeTo(sample, 1e-12));
    }
    await tester.pump(const Duration(milliseconds: 51));
    expect(find.byKey(dialog), findsNothing);
  });

  testWidgets('General dialog inherits the default focus and restores the old target',
      (tester) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await tester.pumpWidget(app(home: Focus(
      focusNode: focus,
      child: const SizedBox(key: origin),
    )));
    focus.requestFocus();
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);

    final context = tester.element(find.byKey(origin));
    showGeneralDialog<void>(
      context: context,
      pageBuilder: (_, _, _) => const SizedBox(key: dialog),
    );
    await tester.pumpAndSettle();
    expect(FocusScope.of(tester.element(find.byKey(dialog))).hasPrimaryFocus, isTrue);
    expect(focus.hasPrimaryFocus, isFalse);

    Navigator.of(context).pop();
    await tester.pumpAndSettle();
    expect(focus.hasPrimaryFocus, isTrue);
  });
}
