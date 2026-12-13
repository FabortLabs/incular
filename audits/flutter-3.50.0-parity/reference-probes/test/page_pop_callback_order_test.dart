import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Page extends Page<String> {
  _Page(String label, this.child, {super.canPop, super.onPopInvoked})
    : super(key: ValueKey(label), name: label);

  final Widget child;

  @override
  Route<String> createRoute(BuildContext context) {
    return PageRouteBuilder<String>(
      settings: this,
      pageBuilder: (_, _, _) => child,
    );
  }
}

void main() {
  testWidgets('PopScope reports a guarded attempt before its Page', (
    tester,
  ) async {
    final nav = GlobalKey<NavigatorState>();
    final scopeCanPop = ValueNotifier(true);
    addTearDown(scopeCanPop.dispose);
    final trace = <(String, bool, String?)>[];
    final root = _Page('root', const Text('root'));
    final detail = ValueListenableBuilder<bool>(
      valueListenable: scopeCanPop,
      builder: (_, allow, _) => PopScope<String>(
        canPop: allow,
        onPopInvokedWithResult: (didPop, result) =>
            trace.add(('scope', didPop, result)),
        child: const Text('detail'),
      ),
    );
    Future<void> mount(bool allowPage) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Navigator(
          key: nav,
          pages: [
            root,
            _Page(
              'detail',
              detail,
              canPop: allowPage,
              onPopInvoked: (didPop, result) =>
                  trace.add(('page', didPop, result)),
            ),
          ],
          onDidRemovePage: (_) {},
        ),
      ),
    );
    await mount(false);
    await nav.currentState!.maybePop('page veto');
    await tester.pumpAndSettle();
    expect(find.text('detail'), findsOneWidget);
    expect(trace, [
      ('scope', false, 'page veto'),
      ('page', false, 'page veto'),
    ]);
    trace.clear();

    scopeCanPop.value = false;
    await mount(true);
    await nav.currentState!.maybePop('scope veto');
    await tester.pumpAndSettle();
    expect(find.text('detail'), findsOneWidget);
    expect(trace, [
      ('scope', false, 'scope veto'),
      ('page', false, 'scope veto'),
    ]);
    trace.clear();

    scopeCanPop.value = true;
    await tester.pump();
    await nav.currentState!.maybePop('accepted');
    await tester.pumpAndSettle();
    expect(find.text('detail'), findsNothing);
    expect(find.text('root'), findsOneWidget);
    expect(trace, [('scope', true, 'accepted'), ('page', true, 'accepted')]);
  });
}
