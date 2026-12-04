import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A mounted detector can replace recognizers during layout', (
    tester,
  ) async {
    final key = GlobalKey<RawGestureDetectorState>();
    var declaredTaps = 0;
    var layoutTaps = 0;
    Map<Type, GestureRecognizerFactory> tap(VoidCallback callback) => {
      TapGestureRecognizer:
          GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
            TapGestureRecognizer.new,
            (recognizer) => recognizer.onTap = callback,
          ),
    };
    Widget app(double width, {bool replace = true}) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox(
          width: width,
          height: 60,
          child: RawGestureDetector(
            key: key,
            behavior: HitTestBehavior.opaque,
            gestures: tap(() => declaredTaps++),
            child: LayoutBuilder(
              builder: (context, constraints) {
                if (replace) {
                  key.currentState!.replaceGestureRecognizers(
                    constraints.maxWidth < 100 ? {} : tap(() => layoutTaps++),
                  );
                }
                return const SizedBox.expand();
              },
            ),
          ),
        ),
      ),
    );
    await tester.pumpWidget(app(120));
    final state = key.currentState!;
    await tester.tap(find.byKey(key));
    expect((declaredTaps, layoutTaps), (0, 1));
    expect(() => state.replaceGestureRecognizers({}), throwsFlutterError);

    await tester.pumpWidget(app(80));
    expect(key.currentState, same(state));
    await tester.tap(find.byKey(key));
    expect((declaredTaps, layoutTaps), (0, 1));

    await tester.pumpWidget(app(80, replace: false));
    expect(key.currentState, same(state));
    await tester.tap(find.byKey(key));
    expect((declaredTaps, layoutTaps), (1, 1));
  });
}
