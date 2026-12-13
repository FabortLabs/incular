import 'dart:ui' show lerpDouble;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Rect customPath(Rect from, Rect to, double t) {
  return Rect.fromLTWH(
    lerpDouble(from.left, to.left, t * t)!,
    lerpDouble(from.top, to.top, t)! + 64 * t * (1 - t),
    lerpDouble(from.width, to.width, t)!,
    lerpDouble(from.height, to.height, t)!,
  );
}

class CustomPathTween extends RectTween {
  CustomPathTween(Rect? begin, Rect? end) : super(begin: begin, end: end);

  @override
  Rect lerp(double t) => customPath(begin!, end!, t);
}

void main() {
  for (final bool custom in <bool>[true, false]) {
    testWidgets('Hero rectangle stays in the mounted navigator coordinates, custom=${custom}', (
      WidgetTester tester,
    ) async {
      final nav = GlobalKey<NavigatorState>();
      final controller = HeroController();
      addTearDown(controller.dispose);
      const shuttle = ValueKey<String>('rect shuttle');
      final double leftPadding = custom ? 0 : 10;
      final Rect home = Rect.fromLTWH(leftPadding, 0, 100, 100);
      final Rect detail = Rect.fromLTWH(350 + leftPadding / 2, 200, 100, 200);

      Widget page(Rect world) {
        return Stack(children: <Widget>[
          Positioned(
            left: world.left - leftPadding, top: world.top,
            child: Hero(
              tag: 'rect',
              curve: Curves.linear,
              reverseCurve: Curves.linear,
              createRectTween: custom ? CustomPathTween.new : (Rect? a, Rect? b) => RectTween(begin: a, end: b),
              flightShuttleBuilder: (_, _, _, _, _) => const SizedBox(key: shuttle),
              child: SizedBox(width: world.width, height: world.height),
            ),
          ),
        ]);
      }

      await tester.pumpWidget(Directionality(textDirection: TextDirection.ltr, child:
        Padding(padding: EdgeInsets.only(left: leftPadding), child: HeroControllerScope(
          controller: controller,
          child: Navigator(key: nav, onGenerateRoute: (_) => PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => page(home),
          )),
        )),
      ));
      nav.currentState!.push<void>(
        PageRouteBuilder<void>(pageBuilder: (_, _, _) => page(detail)),
      );
      for (final bool pop in <bool>[false, true]) {
        if (pop) {
          nav.currentState!.pop<void>();
        }
        await tester.pump();
        await tester.pump();
        final Rect from = pop ? detail : home;
        final Rect to = pop ? home : detail;
        expect(tester.getRect(find.byKey(shuttle)), from);
        for (final double progress in <double>[0.25, 0.5, 0.75]) {
          await tester.pump(const Duration(milliseconds: 75));
          final Rect expected = custom ? customPath(from, to, progress) : Rect.lerp(from, to, progress)!;
          expect(tester.getRect(find.byKey(shuttle)), within<Rect>(distance: 0.001, from: expected));
        }
        await tester.pumpAndSettle();
        expect(find.byKey(shuttle), findsNothing);
      }
    });
  }
}
