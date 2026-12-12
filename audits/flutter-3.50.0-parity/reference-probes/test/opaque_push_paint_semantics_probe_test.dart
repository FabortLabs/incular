import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'An opaque push paints the prior route without exposing its semantics',
    (tester) async {
      final handle = tester.ensureSemantics();
      Set<String> labels() {
        final result = <String>{};
        bool visit(SemanticsNode node) {
          result.add(node.getSemanticsData().label);
          node.visitChildren(visit);
          return true;
        }

        visit(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!);
        return result;
      }

      try {
        final navigator = GlobalKey<NavigatorState>();
        final capture = GlobalKey();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: RepaintBoundary(
              key: capture,
              child: Navigator(
                key: navigator,
                onGenerateRoute: (settings) {
                  final first = settings.name == '/';
                  return PageRouteBuilder<void>(
                    settings: settings,
                    pageBuilder: (_, _, _) => Align(
                      alignment: first ? Alignment.topLeft : Alignment.topRight,
                      child: Semantics(
                        container: true,
                        label: first ? 'Previous' : 'Current',
                        child: SizedBox(
                          width: 20,
                          height: 20,
                          child: ColoredBox(
                            color: first
                                ? const Color(0xffff0000)
                                : const Color(0xff00ff00),
                          ),
                        ),
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
        );
        expect(labels(), contains('Previous'));
        navigator.currentState!.pushNamed<void>('/next');
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 150));
        expect(labels(), contains('Current'));
        expect(labels(), isNot(contains('Previous')));
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(capture),
        );
        await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            int pixelAt(int x, int y) =>
                data.getUint32((y * image.width + x) * 4);
            expect(pixelAt(10, 10), 0xff0000ff);
            expect(pixelAt(790, 10), 0x00ff00ff);
          } finally {
            image.dispose();
          }
        });
      } finally {
        handle.dispose();
      }
    },
  );
}
