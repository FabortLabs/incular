import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const homeKey = ValueKey<String>('home');

class _CurvedPopup extends PopupRoute<void> {
  @override
  Color get barrierColor => const Color(0xff000000);

  @override
  bool get barrierDismissible => false;

  @override
  String? get barrierLabel => null;

  @override
  Duration get transitionDuration => const Duration(milliseconds: 100);

  @override
  Animation<double> createAnimation() =>
      CurvedAnimation(parent: super.createAnimation(), curve: Curves.easeOutExpo);

  @override
  Widget buildPage(BuildContext context, Animation<double> animation,
      Animation<double> secondaryAnimation) =>
      const SizedBox(width: 80, height: 80);
}

void main() {
  testWidgets('Barrier eases the route primary animation rather than the raw clock',
      (tester) async {
    await tester.pumpWidget(WidgetsApp(
      color: const Color(0xff000000),
      home: const SizedBox(key: homeKey),
      pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
        settings: settings,
        pageBuilder: (context, _, _) => builder(context),
      ),
    ));
    final popup = _CurvedPopup();
    Navigator.of(tester.element(find.byKey(homeKey))).push(popup);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));

    expect(popup.controller!.value, .5);
    final barrier = tester.widget<AnimatedModalBarrier>(find.byType(AnimatedModalBarrier));
    expect(barrier.color.value!.alpha, greaterThan(250));
  });
}
