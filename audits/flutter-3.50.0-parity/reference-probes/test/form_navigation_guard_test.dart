import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Form reports denied and approved typed pops while retaining the field',
    (WidgetTester tester) async {
      final navigator = GlobalKey<NavigatorState>();
      final allowed = ValueNotifier<bool>(false);
      addTearDown(allowed.dispose);
      final reports = <(bool, Object?)>[];
      await tester.pumpWidget(
        WidgetsApp(
          navigatorKey: navigator,
          color: const Color(0xff000000),
          home: const SizedBox(),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
        ),
      );
      final route = navigator.currentState!.push<int>(
        PageRouteBuilder<int>(
          pageBuilder: (_, _, _) => ValueListenableBuilder<bool>(
            valueListenable: allowed,
            builder: (_, canPop, _) => Form(
              canPop: canPop,
              onPopInvokedWithResult: (didPop, result) =>
                  reports.add((didPop, result)),
              child: FormField<String>(
                initialValue: 'draft',
                builder: (_) => const SizedBox(),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final field = tester.state<FormFieldState<String>>(
        find.byType(FormField<String>),
      );
      field.didChange('edited');
      expect(await navigator.currentState!.maybePop(13), isTrue);
      expect(reports, <(bool, Object?)>[(false, 13)]);
      allowed.value = true;
      await tester.pump();
      expect(tester.state(find.byType(FormField<String>)), same(field));
      expect(field.value, 'edited');
      expect(await navigator.currentState!.maybePop(17), isTrue);
      await tester.pumpAndSettle();
      expect(reports, <(bool, Object?)>[(false, 13), (true, 17)]);
      expect(await route, 17);
    },
  );

  testWidgets('Form awaits legacy decisions without committing a pending pop', (
    WidgetTester tester,
  ) async {
    final navigator = GlobalKey<NavigatorState>();
    final decisions = <Completer<bool>>[];
    await tester.pumpWidget(
      WidgetsApp(
        navigatorKey: navigator,
        color: const Color(0xff000000),
        home: const SizedBox(),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
      ),
    );
    unawaited(
      navigator.currentState!.push<void>(
        PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => Form(
            onWillPop: () {
              final decision = Completer<bool>();
              decisions.add(decision);
              return decision.future;
            },
            child: const SizedBox(),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final first = navigator.currentState!.maybePop();
    expect(decisions, hasLength(1));
    expect(navigator.currentState!.canPop(), isTrue);
    decisions.first.complete(false);
    expect(await first, isTrue);
    expect(navigator.currentState!.canPop(), isTrue);
    final second = navigator.currentState!.maybePop();
    expect(decisions, hasLength(2));
    decisions.last.complete(true);
    expect(await second, isTrue);
    await tester.pumpAndSettle();
    expect(navigator.currentState!.canPop(), isFalse);
  });

  test('modern and legacy Form callbacks cannot be mixed', () {
    expect(
      () => Form(
        canPop: true,
        onWillPop: () async => true,
        child: const SizedBox(),
      ),
      throwsAssertionError,
    );
    expect(
      () => Form(
        onPopInvoked: (_) {},
        onPopInvokedWithResult: (_, _) {},
        child: const SizedBox(),
      ),
      throwsAssertionError,
    );
  });
}
