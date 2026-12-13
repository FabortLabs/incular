import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A null drag can be accepted without a move or drop payload', (
    tester,
  ) async {
    final candidates = <List<int?>>[];
    final acceptances = <bool>[];
    final events = <String>[];
    const source = ValueKey('source');
    const target = ValueKey('target');
    const feedback = ValueKey('feedback');

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Overlay(
          initialEntries: [
            OverlayEntry(
              builder: (_) => Column(
                children: [
                  Draggable<int>(
                    child: const ColoredBox(
                      key: source,
                      color: Color(0xff000000),
                      child: SizedBox(width: 80, height: 20),
                    ),
                    feedback: const SizedBox(
                      key: feedback,
                      width: 80,
                      height: 20,
                    ),
                    onDragEnd: (details) =>
                        acceptances.add(details.wasAccepted),
                  ),
                  DragTarget<int>(
                    builder: (_, candidate, rejected) {
                      candidates.add(List.of(candidate));
                      expect(rejected, isEmpty);
                      return const SizedBox(
                        key: target,
                        width: 80,
                        height: 100,
                      );
                    },
                    onMove: (_) => events.add('move'),
                    onAcceptWithDetails: (_) => events.add('drop'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );

    expect(candidates.last, isEmpty);
    expect(find.byKey(feedback), findsNothing);
    final pointer = await tester.startGesture(
      tester.getCenter(find.byKey(source)),
    );
    await tester.pump();
    expect(find.byKey(feedback), findsOneWidget);
    await pointer.moveTo(tester.getCenter(find.byKey(target)));
    await tester.pump();
    expect(candidates.last, [null]);
    expect(events, isEmpty);
    await pointer.up();
    await tester.pump();
    expect(find.byKey(feedback), findsNothing);
    expect(candidates.last, isEmpty);
    expect(acceptances, [true]);
    expect(events, isEmpty);
  });
}
