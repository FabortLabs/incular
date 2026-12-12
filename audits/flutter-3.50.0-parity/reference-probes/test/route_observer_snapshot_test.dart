import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Observer with WidgetsBindingObserver {
  _Observer(this.callback);
  final Future<bool> Function(String) callback;

  @override
  Future<bool> didPushRouteInformation(RouteInformation routeInformation) =>
      callback(routeInformation.uri.path);
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  test('removal affects only new platform route snapshots', () async {
    final gate = Completer<bool>();
    final entered = Completer<void>();
    final claimed = <String>[];
    final early = _Observer((path) async {
      if (path == '/first') {
        entered.complete();
        return gate.future;
      }
      return false;
    });
    final later = _Observer((path) async {
      claimed.add(path);
      return true;
    });
    binding.addObserver(early);
    binding.addObserver(later);
    addTearDown(() {
      binding.removeObserver(early);
      binding.removeObserver(later);
      if (!gate.isCompleted) {
        gate.complete(false);
      }
    });

    final first = binding.handlePushRoute('/first');
    await entered.future;
    expect(binding.removeObserver(later), isTrue);
    expect(await binding.handlePushRoute('/second'), isFalse);
    expect(claimed, isEmpty);

    gate.complete(false);
    expect(await first, isTrue);
    expect(claimed, <String>['/first']);
    expect(await binding.handlePushRoute('/third'), isFalse);
    expect(claimed, <String>['/first']);
  });
}
