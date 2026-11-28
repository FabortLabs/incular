import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Run extends Intent {
  const _Run();
}

class _Other extends Intent {}

class _Toggle extends Action<_Run> {
  bool _enabled = true;

  @override
  bool get isActionEnabled => _enabled;

  set enabled(bool value) {
    if (value != _enabled) {
      _enabled = value;
      notifyActionListeners();
    }
  }

  @override
  void invoke(_Run intent) {}
}

void main() {
  testWidgets('live enabled lookup and retained reader invalidation differ', (
    tester,
  ) async {
    final outer = _Toggle();
    final middle = _Toggle();
    final seen = <bool>[];
    late Action<_Run> found;
    final reader = Builder(
      builder: (context) {
        found = Actions.find<_Run>(context);
        seen.add(found.isActionEnabled);
        return const SizedBox.shrink();
      },
    );
    final inner = Builder(
      builder: (context) => Actions(
        actions: <Type, Action<Intent>>{
          _Run: Action<_Run>.overridable(
            defaultAction: _Toggle(),
            context: context,
          ),
        },
        child: reader,
      ),
    );
    var useMiddle = true;
    late StateSetter updateMiddle;
    await tester.pumpWidget(
      Actions(
        actions: <Type, Action<Intent>>{_Run: outer},
        child: StatefulBuilder(
          builder: (context, setState) {
            updateMiddle = setState;
            return Actions(
              actions: <Type, Action<Intent>>{
                if (useMiddle) _Run: middle,
                if (!useMiddle) _Other: DoNothingAction(),
              },
              child: inner,
            );
          },
        ),
      ),
    );
    expect(seen, <bool>[true]);
    outer.enabled = false;
    await tester.pump();
    expect(seen, <bool>[true]);
    middle.enabled = false;
    await tester.pump();
    // The retained reader and the no-intent getter still report enabled.
    // Resolving the concrete intent sees the disabled middle action.
    expect(seen, <bool>[true]);
    expect(found.isActionEnabled, isTrue);
    expect(found.isEnabled(const _Run()), isFalse);

    updateMiddle(() => useMiddle = false);
    await tester.pump();
    expect(found.isEnabled(const _Run()), isFalse);
    outer.enabled = true;
    await tester.pump();
    expect(found.isEnabled(const _Run()), isTrue);
  });
}
