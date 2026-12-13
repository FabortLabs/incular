import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const overlay = MediaQueryData(padding: EdgeInsets.only(top: 3), viewInsets: EdgeInsets.only(top: 5));
const home = MediaQueryData(padding: EdgeInsets.only(top: 12), viewInsets: EdgeInsets.only(top: 7));
const detail = MediaQueryData(padding: EdgeInsets.only(top: 36), viewInsets: EdgeInsets.only(top: 44));

Widget marker(String name) {
  return SizedBox(
    key: ValueKey<String>('${name} body'),
    width: 160,
    height: 160,
    child: Builder(
      builder: (BuildContext context) {
        final media = MediaQuery.of(context);
        return Stack(
          children: <Widget>[
            Positioned(
              left: media.viewInsets.top,
              top: media.padding.top,
              child: SizedBox(key: ValueKey<String>('${name} marker'), width: 6, height: 6),
            ),
          ],
        );
      },
    ),
  );
}

Widget heroPage(String name, MediaQueryData media, bool custom) {
  return MediaQuery(
    data: media,
    child: Stack(
      children: <Widget>[
        Positioned(
          left: name == 'home' ? 10 : 100,
          top: 20,
          child: Hero(
            tag: 'padding',
            curve: Curves.linear,
            reverseCurve: Curves.linear,
            flightShuttleBuilder: custom ? (_, _, _, _, _) => marker('custom') : null,
            child: marker(name),
          ),
        ),
      ],
    ),
  );
}

Offset paddingAndInset(WidgetTester tester, String name) {
  final body = tester.getTopLeft(find.byKey(ValueKey<String>('${name} body')));
  final mark = tester.getTopLeft(find.byKey(ValueKey<String>('${name} marker')));
  return mark - body;
}

void main() {
  for (final bool custom in <bool>[false, true]) {
    testWidgets('mounted Hero shuttle respects media fields, custom=${custom}', (WidgetTester tester) async {
      final navigator = GlobalKey<NavigatorState>();
      final controller = HeroController();
      addTearDown(controller.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: overlay,
            child: HeroControllerScope(
              controller: controller,
              child: Navigator(
                key: navigator,
                onGenerateRoute: (_) =>
                    PageRouteBuilder<void>(pageBuilder: (_, _, _) => heroPage('home', home, custom)),
              ),
            ),
          ),
        ),
      );
      expect(paddingAndInset(tester, 'home'), const Offset(7, 12));
      navigator.currentState!.push<void>(
        PageRouteBuilder<void>(pageBuilder: (_, _, _) => heroPage('detail', detail, custom)),
      );
      await tester.pump();
      await tester.pump();
      expect(paddingAndInset(tester, custom ? 'custom' : 'detail'), custom ? const Offset(5, 3) : const Offset(44, 12));
      await tester.pump(const Duration(milliseconds: 150));
      expect(paddingAndInset(tester, custom ? 'custom' : 'detail'), custom ? const Offset(5, 3) : const Offset(44, 24));
      await tester.pump(const Duration(milliseconds: 151));
      expect(paddingAndInset(tester, 'detail'), const Offset(44, 36));

      navigator.currentState!.pop<void>();
      await tester.pump();
      await tester.pump();
      expect(paddingAndInset(tester, custom ? 'custom' : 'home'), custom ? const Offset(5, 3) : const Offset(7, 36));
      await tester.pump(const Duration(milliseconds: 150));
      expect(paddingAndInset(tester, custom ? 'custom' : 'home'), custom ? const Offset(5, 3) : const Offset(7, 24));
      await tester.pump(const Duration(milliseconds: 151));
      expect(paddingAndInset(tester, 'home'), const Offset(7, 12));
    });
  }
}
