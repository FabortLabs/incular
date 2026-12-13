import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (accepted, detach) in [
    (false, false),
    (true, false),
    (false, true),
    (true, true),
  ]) {
    testWidgets(
      'drag keeps its avatar and uses live callbacks (accepted=$accepted, detached=$detach)',
      (tester) async {
        const sourceKey = ValueKey('drag source');
        const targetKey = ValueKey('drag target');
        final calls = <String>[];
        late StateSetter rebuild;
        var version = 1;
        var showSource = true;

        final entry = OverlayEntry(
          builder: (context) => StatefulBuilder(
            builder: (context, setState) {
              rebuild = setState;
              final current = version;
              return Align(
                alignment: Alignment.topLeft,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (showSource)
                      Draggable<int>(
                        key: sourceKey,
                        data: current,
                        dragAnchorStrategy: pointerDragAnchorStrategy,
                        feedback: SizedBox(
                          width: 40,
                          height: 20,
                          child: Text('feedback $current'),
                        ),
                        childWhenDragging: SizedBox(
                          width: 100,
                          height: 80,
                          child: Center(child: Text('held $current')),
                        ),
                        onDragUpdate: (_) => calls.add('update $current'),
                        onDragEnd: (details) =>
                            calls.add('end $current ${details.wasAccepted}'),
                        onDragCompleted: () => calls.add('complete $current'),
                        onDraggableCanceled: (_, _) =>
                            calls.add('cancel $current'),
                        child: const SizedBox(
                          width: 100,
                          height: 80,
                          child: Text('source'),
                        ),
                      )
                    else
                      const SizedBox(width: 100, height: 80),
                    const SizedBox(width: 100),
                    DragTarget<int>(
                      onAcceptWithDetails: (details) =>
                          calls.add('accept ${details.data}'),
                      builder: (context, candidates, rejected) =>
                          const SizedBox(
                            key: targetKey,
                            width: 100,
                            height: 80,
                            child: Text('target'),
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
            child: Overlay(initialEntries: [entry]),
          ),
        );
        final source = tester.element(find.byKey(sourceKey));
        final drag = await tester.startGesture(
          tester.getCenter(find.byKey(sourceKey)),
        );
        await drag.moveBy(const Offset(24, 0));
        await tester.pump();
        expect(find.text('held 1'), findsOneWidget);
        expect(find.text('feedback 1'), findsOneWidget);
        calls.clear();

        rebuild(() => version = 2);
        await tester.pump();
        expect(tester.element(find.byKey(sourceKey)), same(source));
        expect(find.text('held 2'), findsOneWidget);
        expect(find.text('feedback 1'), findsOneWidget);
        expect(find.text('feedback 2'), findsNothing);

        if (detach) {
          rebuild(() => showSource = false);
          await tester.pump();
          expect(find.byKey(sourceKey), findsNothing);
          expect(find.text('feedback 1'), findsOneWidget);
        }
        final destination = accepted
            ? tester.getCenter(find.byKey(targetKey))
            : const Offset(360, 40);
        await drag.moveTo(destination);
        await tester.pump();
        expect(calls, detach ? <String>[] : ['update 2']);
        await drag.up();
        await tester.pump();
        expect(calls, [
          if (!detach) 'update 2',
          if (accepted) 'accept 1',
          if (!detach) 'end 2 $accepted',
          if (accepted) 'complete 2' else 'cancel 2',
        ]);
        expect(find.text('feedback 1'), findsNothing);
        expect(find.text('source'), detach ? findsNothing : findsOneWidget);
      },
    );
  }
}
