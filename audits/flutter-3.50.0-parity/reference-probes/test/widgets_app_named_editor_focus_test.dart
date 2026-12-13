import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final nested in <bool>[false, true]) {
    testWidgets('named editors retain focus, nested=$nested', (
      WidgetTester tester,
    ) async {
      final navigator = GlobalKey<NavigatorState>();
      final homeNode = FocusNode();
      final nextNode = FocusNode();
      final homeText = TextEditingController();
      final nextText = TextEditingController();
      addTearDown(homeNode.dispose);
      addTearDown(nextNode.dispose);
      addTearDown(homeText.dispose);
      addTearDown(nextText.dispose);
      const home = ValueKey<String>('home editor');
      const next = ValueKey<String>('next editor');

      Widget editor(
        Key key,
        FocusNode node,
        TextEditingController controller,
        bool autofocus,
      ) {
        return Center(
          child: SizedBox(
            width: 160,
            child: EditableText(
              key: key,
              focusNode: node,
              controller: controller,
              autofocus: autofocus,
              textDirection: TextDirection.ltr,
              style: const TextStyle(color: Color(0xFF000000), fontSize: 16),
              cursorColor: const Color(0xFF000000),
              backgroundCursorColor: const Color(0xFF808080),
            ),
          ),
        );
      }

      Widget homeWidget = editor(home, homeNode, homeText, false);
      if (nested) {
        final Widget nestedHome = homeWidget;
        homeWidget = Navigator(
          onGenerateRoute: (_) =>
              PageRouteBuilder<void>(pageBuilder: (_, _, _) => nestedHome),
        );
      }
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xFF000000),
          navigatorKey: navigator,
          pageRouteBuilder:
              <T>(RouteSettings settings, WidgetBuilder builder) =>
                  PageRouteBuilder<T>(
                    settings: settings,
                    pageBuilder: (_, _, _) => Builder(builder: builder),
                  ),
          home: homeWidget,
          routes: <String, WidgetBuilder>{
            '/next': (_) => editor(next, nextNode, nextText, true),
          },
        ),
      );
      await tester.pumpAndSettle();
      expect(homeNode.hasPrimaryFocus, isFalse);
      await tester.tap(find.byKey(home));
      await tester.pumpAndSettle();
      expect(homeNode.hasPrimaryFocus, isTrue);
      tester.testTextInput.enterText('home');
      await tester.pumpAndSettle();
      expect(homeText.text, 'home');
      final Element oldHome = tester.element(find.byKey(home));

      navigator.currentState!.pushNamed('/next');
      await tester.pumpAndSettle();
      expect(nextNode.hasPrimaryFocus, isTrue);
      expect(homeNode.hasFocus, isFalse);
      tester.testTextInput.enterText('next');
      await tester.pumpAndSettle();
      expect(nextText.text, 'next');
      expect(homeText.text, 'home');

      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(identical(tester.element(find.byKey(home)), oldHome), isTrue);
      expect(homeNode.hasPrimaryFocus, isTrue);
      expect(nextNode.hasFocus, isFalse);
      tester.testTextInput.enterText('home restored');
      await tester.pumpAndSettle();
      expect(homeText.text, 'home restored');
      expect(nextText.text, 'next');
    });
  }
}
