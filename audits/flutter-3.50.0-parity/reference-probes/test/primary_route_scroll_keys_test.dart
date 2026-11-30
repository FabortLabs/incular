import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'page keys from a route sibling use that route primary position',
    (tester) async {
      late ScrollController primary;
      const first = ValueKey<String>('Box 0');
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0x00000000),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, animation, secondaryAnimation) =>
                builder(context),
          ),
          home: Builder(
            builder: (context) {
              primary = PrimaryScrollController.of(context);
              return Stack(
                children: [
                  CustomScrollView(
                    primary: true,
                    slivers: List<Widget>.generate(
                      20,
                      (index) => SliverToBoxAdapter(
                        child: SizedBox(
                          key: ValueKey<String>('Box $index'),
                          height: 50,
                        ),
                      ),
                    ),
                  ),
                  const Positioned(
                    top: 0,
                    left: 0,
                    child: Focus(
                      autofocus: true,
                      child: SizedBox.square(dimension: 1),
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      final row = find.byKey(first, skipOffstage: false);
      expect(primary.offset, 0);
      expect(tester.getRect(row), const Rect.fromLTWH(0, 0, 800, 50));

      await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
      await tester.pumpAndSettle();
      expect(primary.offset, 400);
      expect(tester.getRect(row), const Rect.fromLTWH(0, -400, 800, 50));

      await tester.sendKeyEvent(LogicalKeyboardKey.pageUp);
      await tester.pumpAndSettle();
      expect(primary.offset, 0);
      expect(tester.getRect(row), const Rect.fromLTWH(0, 0, 800, 50));
    },
  );
}
