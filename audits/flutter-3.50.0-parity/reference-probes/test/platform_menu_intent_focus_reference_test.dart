import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Command extends Intent {
  const _Command();
}

final class _MenuChannel extends MethodChannel {
  _MenuChannel() : super('incular_audit/platform_menu');

  Future<dynamic> Function(MethodCall)? incoming;
  final List<MethodCall> outgoing = <MethodCall>[];

  @override
  void setMethodCallHandler(Future<dynamic> Function(MethodCall)? handler) {
    incoming = handler;
  }

  @override
  Future<T?> invokeMethod<T>(String method, [dynamic arguments]) async {
    outgoing.add(MethodCall(method, arguments));
    return null;
  }
}

void main() {
  testWidgets('native menu selection resolves the current primary focus scope', (
    tester,
  ) async {
    final previous = WidgetsBinding.instance.platformMenuDelegate;
    final channel = _MenuChannel();
    WidgetsBinding.instance.platformMenuDelegate = DefaultPlatformMenuDelegate(channel: channel);
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox.shrink());
      WidgetsBinding.instance.platformMenuDelegate = previous;
    });
    final first = FocusNode();
    final second = FocusNode();
    final unmapped = FocusNode();
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    addTearDown(unmapped.dispose);
    final invocations = <String>[];
    Widget scope(String label, FocusNode node) => Actions(
      actions: <Type, Action<Intent>>{
        _Command: CallbackAction<_Command>(onInvoke: (_) => invocations.add(label)),
      },
      child: Focus(focusNode: node, child: const SizedBox(width: 10, height: 10)),
    );
    await tester.pumpWidget(
      TestWidgetsApp(
        home: PlatformMenuBar(
          menus: const <PlatformMenuItem>[
            PlatformMenu(label: 'Tools', menus: <PlatformMenuItem>[
              PlatformMenuItem(label: 'Run', onSelectedIntent: _Command()),
              PlatformMenuItem(label: 'Unavailable'),
            ]),
          ],
          child: Column(
            children: <Widget>[
              scope('first', first),
              scope('second', second),
              Focus(focusNode: unmapped, child: const SizedBox(width: 10, height: 10)),
            ],
          ),
        ),
      ),
    );
    final message = channel.outgoing.lastWhere((call) => call.method == 'Menu.setMenus');
    final wire = message.arguments as Map<Object?, Object?>;
    final menu = (wire['0'] as List).single as Map<Object?, Object?>;
    final entries = menu['children']! as List;
    final run = entries[0] as Map<Object?, Object?>;
    final unavailable = entries[1] as Map<Object?, Object?>;
    expect(run['enabled'], isTrue);
    expect(unavailable['enabled'], isFalse);
    Future<void> select() async {
      await channel.incoming!(MethodCall('Menu.selectedCallback', run['id']));
    }

    first.requestFocus();
    await tester.pump();
    await select();
    second.requestFocus();
    await tester.pump();
    await select();
    unmapped.requestFocus();
    await tester.pump();
    await select();
    expect(invocations, <String>['first', 'second']);
  });
}
