// Authored probe: dates keep live microseconds and checkpoint floor milliseconds.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class Dates extends StatefulWidget {
  const Dates({super.key});

  @override
  State<Dates> createState() => DatesState();
}

class DatesState extends State<Dates> with RestorationMixin {
  final positive = RestorableDateTime(
    DateTime.fromMicrosecondsSinceEpoch(1234567, isUtc: true),
  );
  final negative = RestorableDateTimeN(null);
  final explicitlyNull = RestorableDateTimeN(null);

  @override
  String get restorationId => 'dates';

  @override
  void restoreState(RestorationBucket? oldBucket, bool initialRestore) {
    registerForRestoration(positive, 'ordinary');
    registerForRestoration(negative, 'nullable');
    registerForRestoration(explicitlyNull, 'null');
  }

  void setNegative() => setState(() {
    negative.value = DateTime.fromMicrosecondsSinceEpoch(-1500, isUtc: true);
  });

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();

  @override
  void dispose() {
    positive.dispose();
    negative.dispose();
    explicitlyNull.dispose();
    super.dispose();
  }
}

void main() {
  testWidgets(
    'date restoration preserves only whole milliseconds, including before 1970',
    (tester) async {
      await tester.pumpWidget(
        const RootRestorationScope(restorationId: 'screen', child: Dates()),
      );
      final state = tester.state<DatesState>(find.byType(Dates));
      expect(state.positive.value.microsecondsSinceEpoch, 1234567);
      expect(state.positive.toPrimitives(), 1234);
      expect(state.negative.value, isNull);

      state.setNegative();
      await tester.pump();
      expect(state.negative.value!.microsecondsSinceEpoch, -1500);
      expect(state.negative.toPrimitives(), -2);
      expect(state.explicitlyNull.toPrimitives(), isNull);

      await tester.restartAndRestore();
      final restored = tester.state<DatesState>(find.byType(Dates));
      expect(restored, isNot(same(state)));
      expect(restored.positive.value.microsecondsSinceEpoch, 1234000);
      expect(restored.negative.value!.microsecondsSinceEpoch, -2000);
      expect(restored.explicitlyNull.value, isNull);
    },
  );
}
