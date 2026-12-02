// Augment the original golden with layout samples. The original still runs
// unchanged; this separate probe distinguishes overflow from physical clips.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Zero-elevation physical models keep their own sizes and clip policy',
    (WidgetTester tester) async {
      const label = 'A long long long long long long long string';
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: DefaultTextStyle(
              style: const TextStyle(
                color: Color(0xDD000000),
                fontFamily: 'Roboto',
              ),
              child: Padding(
                padding: const EdgeInsets.all(50),
                child: Row(
                  children: [
                    for (var index = 0; index < 4; index++)
                      const PhysicalModel(
                        color: Color(0xFFFAFAFA),
                        child: Text(label),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final diagnostic = tester.takeException()! as FlutterError;
      final summary = diagnostic.diagnostics.first;
      expect(summary.level, DiagnosticLevel.summary);
      expect(
        summary.toString(),
        'A RenderFlex overflowed by 1708 pixels on the right.',
      );
      final row = find.byType(Row);
      expect(tester.getRect(row), const Rect.fromLTWH(50, 50, 700, 500));
      final surfaces = find.byType(PhysicalModel);
      for (var index = 0; index < 4; index++) {
        final surface = surfaces.at(index);
        final render = tester.renderObject<RenderPhysicalModel>(surface);
        expect(render.elevation, 0);
        expect(render.clipBehavior, Clip.none);
        expect(
          tester.getRect(surface),
          Rect.fromLTWH(50.0 + index * 602.0, 293, 602, 14),
        );
      }
    },
  );
}
