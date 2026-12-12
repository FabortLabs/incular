import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Cell extends StatefulWidget {
  const _Cell(this.name, this.log, this.child, {super.key});

  final String name;
  final List<String> log;
  final Widget child;

  @override
  State<_Cell> createState() => _CellState();
}

class _CellState extends State<_Cell> {
  @override
  void activate() {
    super.activate();
    widget.log.add('${widget.name}:activate');
  }

  @override
  void deactivate() {
    widget.log.add('${widget.name}:deactivate');
    super.deactivate();
  }

  @override
  Widget build(BuildContext context) {
    widget.log.add('${widget.name}:build');
    return widget.child;
  }
}

void main() {
  testWidgets('Retained activation follows detachment and precedes builds', (
    tester,
  ) async {
    final key = GlobalKey();
    final log = <String>[];
    final subtree = _Cell(
      'outer',
      log,
      _Cell('inner', log, const SizedBox()),
      key: key,
    );
    Widget parent() => Center(key: UniqueKey(), child: subtree);
    final initial = parent();
    await tester.pumpWidget(initial);
    final original = tester.state<_CellState>(find.byKey(key));
    expect(log, ['outer:build', 'inner:build']);
    log.clear();

    await tester.pumpWidget(initial);
    expect(log, isEmpty);

    for (var move = 0; move < 2; move++) {
      await tester.pumpWidget(parent());
      expect(log, [
        'outer:deactivate',
        'inner:deactivate',
        'outer:activate',
        'inner:activate',
        'outer:build',
        'inner:build',
      ]);
      expect(tester.state<_CellState>(find.byKey(key)), same(original));
      log.clear();
    }

    await tester.pumpWidget(const SizedBox());
    expect(log, ['outer:deactivate', 'inner:deactivate']);
    expect(original.mounted, isFalse);
  });
}
