import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class ProbeTheme extends InheritedTheme {
  const ProbeTheme({required this.value, required super.child});
  final int value;

  @override
  Widget wrap(BuildContext context, Widget child) =>
      ProbeTheme(value: value, child: child);

  @override
  bool updateShouldNotify(ProbeTheme oldWidget) => oldWidget.value != value;
}

class Unmarked extends InheritedWidget {
  const Unmarked({required super.child});

  @override
  bool updateShouldNotify(Unmarked oldWidget) => false;
}

void main() {
  testWidgets(
    'capture freezes the closest marked theme and excludes plain data',
    (WidgetTester tester) async {
      CapturedThemes? snapshot;

      Widget source(int value) => ProbeTheme(
        value: 1,
        child: Unmarked(
          child: ProbeTheme(
            value: value,
            child: Builder(
              builder: (BuildContext context) {
                snapshot ??= InheritedTheme.capture(from: context, to: null);
                final int live = context
                    .dependOnInheritedWidgetOfExactType<ProbeTheme>()!
                    .value;
                return Text('source $live', textDirection: TextDirection.ltr);
              },
            ),
          ),
        ),
      );

      await tester.pumpWidget(source(2));
      expect(find.text('source 2'), findsOneWidget);
      await tester.pumpWidget(source(3));
      expect(find.text('source 3'), findsOneWidget);

      await tester.pumpWidget(
        snapshot!.wrap(
          Builder(
            builder: (BuildContext context) {
              expect(context.getInheritedWidgetOfExactType<Unmarked>(), isNull);
              return InheritedTheme.captureAll(
                context,
                Builder(
                  builder: (BuildContext target) {
                    final int captured = target
                        .dependOnInheritedWidgetOfExactType<ProbeTheme>()!
                        .value;
                    return Text(
                      'captured $captured',
                      textDirection: TextDirection.ltr,
                    );
                  },
                ),
              );
            },
          ),
        ),
      );
      expect(find.text('captured 2'), findsOneWidget);
    },
  );
}
