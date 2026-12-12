// Authored probe: a value and a child bucket with the same ID are separate.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('disposing a child bucket cannot remove its parent value of the same ID', (
    tester,
  ) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.restoration,
      (call) async => call.method == 'get' ? {'enabled': true, 'data': null} : null,
    );
    final manager = RestorationManager();
    addTearDown(manager.dispose);
    final root = (await manager.rootBucket)!;
    final child = root.claimChild('child1', debugOwner: 'child');
    final sibling = root.claimChild('child10', debugOwner: 'sibling');
    addTearDown(sibling.dispose);
    root.write('child1', 'parent value');
    child.write('nested', 7);
    sibling.write('nested', 9);

    child.dispose();
    expect(root.read<String>('child1'), 'parent value');
    expect(sibling.read<int>('nested'), 9);
    final next = root.claimChild('child1', debugOwner: 'replacement');
    addTearDown(next.dispose);
    expect(next.read<int>('nested'), isNull);
    expect(root.read<String>('child1'), 'parent value');
  });
}
