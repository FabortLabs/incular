import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (initiallyAccepted, reenter) in [
    (false, false),
    (true, false),
    (false, true),
    (true, true),
  ]) {
    testWidgets(
      'rebuilding an entered target preserves admission (initial=$initiallyAccepted, reenter=$reenter)',
      (tester) async {
        final calls = <String>[];
        final admissions = <int>[];
        const source = ValueKey('source');
        const targetKey = ValueKey('target');
        late StateSetter rebuild;
        var version = 1;
        final base = OverlayEntry(
          builder: (context) => StatefulBuilder(
            builder: (context, setState) {
              rebuild = setState;
              final current = version;
              return Align(
                alignment: Alignment.topLeft,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Draggable<int>(
                      data: 1,
                      hitTestBehavior: HitTestBehavior.opaque,
                      dragAnchorStrategy: pointerDragAnchorStrategy,
                      feedback: SizedBox(width: 20, height: 20),
                      child: SizedBox(key: source, width: 100, height: 80),
                    ),
                    const SizedBox(width: 100),
                    DragTarget<int>(
                      key: targetKey,
                      onWillAcceptWithDetails: (_) {
                        admissions.add(current);
                        return current == 1
                            ? initiallyAccepted
                            : !initiallyAccepted;
                      },
                      onMove: (details) =>
                          calls.add('move $current ${details.data}'),
                      onLeave: (data) => calls.add('leave $current $data'),
                      onAcceptWithDetails: (details) =>
                          calls.add('accept $current ${details.data}'),
                      builder: (context, candidates, rejected) => SizedBox(
                        width: 100,
                        height: 80,
                        child: Text(
                          candidates.isNotEmpty
                              ? 'candidate $current ${candidates.single}'
                              : rejected.isNotEmpty
                              ? 'rejected $current ${rejected.single}'
                              : 'idle $current',
                        ),
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        );
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Overlay(initialEntries: [base]),
          ),
        );
        final target = tester.element(find.byKey(targetKey));
        final type = initiallyAccepted ? 'candidate' : 'rejected';
        final contact = await tester.startGesture(
          tester.getCenter(find.byKey(source)),
        );
        await contact.moveTo(const Offset(250, 40));
        await tester.pump();
        expect(admissions, [1]);
        expect(find.text('$type 1 1'), findsOneWidget);
        calls.clear();
        rebuild(() => version = 2);
        await tester.pump();
        expect(tester.element(find.byKey(targetKey)), same(target));
        expect(find.text('$type 2 1'), findsOneWidget);
        expect(admissions, [1]);
        await contact.moveTo(const Offset(260, 40));
        await tester.pump();
        expect(calls, ['move 2 1']);
        final accepted = reenter ? !initiallyAccepted : initiallyAccepted;
        if (reenter) {
          await contact.moveTo(const Offset(360, 40));
          await tester.pump();
          expect(find.text('idle 2'), findsOneWidget);
          await contact.moveTo(const Offset(250, 40));
          await tester.pump();
          final updated = accepted ? 'candidate' : 'rejected';
          expect(find.text('$updated 2 1'), findsOneWidget);
        }
        if (!accepted) {
          await contact.moveTo(const Offset(360, 40));
          await tester.pump();
        }
        await contact.up();
        await tester.pump();
        expect(admissions, [1, if (reenter) 2]);
        expect(calls, [
          'move 2 1',
          if (reenter) ...['leave 2 1', 'move 2 1'],
          accepted ? 'accept 2 1' : 'leave 2 1',
        ]);
        expect(find.text('idle 2'), findsOneWidget);
      },
    );
  }
}
