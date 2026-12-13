import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Counter extends StatefulWidget {
  const _Counter({
    required this.focus,
    required this.onFocus,
    required this.onHit,
    super.key,
  });
  final FocusNode focus;
  final ValueChanged<bool> onFocus;
  final ValueChanged<int> onHit;

  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  int count = 0;

  void update(int next) => setState(() {
    count = next;
  });

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: widget.focus,
    onFocusChange: widget.onFocus,
    child: Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: (_) => widget.onHit(count),
      child: const SizedBox.square(dimension: 50),
    ),
  );
}

void main() {
  testWidgets(
    'a keyed anchor can become the popup without losing focus or state',
    (tester) async {
      final focus = FocusNode();
      final focusChanges = <bool>[];
      final hits = <(int, int)>[];
      final aKey = GlobalKey<_CounterState>();
      final bKey = GlobalKey();
      final controller = OverlayPortalController()..show();
      addTearDown(focus.dispose);
      final a = _Counter(
        key: aKey,
        focus: focus,
        onFocus: focusChanges.add,
        onHit: (count) => hits.add((1, count)),
      );
      final b = Listener(
        key: bKey,
        behavior: HitTestBehavior.opaque,
        onPointerDown: (_) => hits.add((2, 0)),
        child: const SizedBox.square(dimension: 50),
      );
      late StateSetter rebuild;
      var swapped = false;
      final entry = OverlayEntry(
        builder: (_) => StatefulBuilder(
          builder: (context, setter) {
            rebuild = setter;
            Widget branch = OverlayPortal(
              controller: controller,
              child: swapped ? b : a,
              overlayChildBuilder: (_) => Positioned(
                left: 130,
                top: 105,
                width: 50,
                height: 50,
                child: swapped ? a : b,
              ),
            );
            for (var i = 0; i < 50; i++) {
              branch = SizedBox.square(dimension: 50, child: branch);
            }
            return Align(alignment: Alignment.topLeft, child: branch);
          },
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
      focus.requestFocus();
      await tester.pump();
      final original = aKey.currentState!;
      final bElement = bKey.currentContext;
      original.update(7);
      await tester.pump();
      final oldA = tester.getCenter(find.byKey(aKey));
      final oldB = tester.getCenter(find.byKey(bKey));
      expect(focus.hasPrimaryFocus, isTrue);
      expect(focusChanges, [true]);

      rebuild(() {
        swapped = true;
      });
      await tester.pump();
      expect(aKey.currentState, same(original));
      expect(bKey.currentContext, same(bElement));
      expect(tester.getCenter(find.byKey(aKey)), oldB);
      expect(tester.getCenter(find.byKey(bKey)), oldA);
      expect(focus.hasPrimaryFocus, isTrue);
      expect(focusChanges, [true]);
      expect(original.count, 7);
      original.update(8);
      await tester.pump();
      await tester.tapAt(oldA);
      await tester.tapAt(oldB);
      expect(hits, [(2, 0), (1, 8)]);
    },
  );
}
