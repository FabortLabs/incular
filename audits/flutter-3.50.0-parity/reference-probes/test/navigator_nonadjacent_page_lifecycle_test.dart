import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Navigator lifecycles survive a nonadjacent PageView warp', (
    WidgetTester tester,
  ) async {
    final controller = PageController();
    addTearDown(controller.dispose);
    final navigators = List<Widget>.generate(3, (int number) {
      return Navigator(
        key: ValueKey<int>(number),
        pages: <Page<void>>[
          PageRoutePage(number),
        ],
        onDidRemovePage: (Page<Object?> _) {},
      );
    });

    Widget view(List<int> slots) {
      return Directionality(
        textDirection: TextDirection.ltr,
        child: PageView(
          controller: controller,
          children: <Widget>[for (final int index in slots) navigators[index]],
        ),
      );
    }

    await tester.pumpWidget(view(<int>[0, 1, 2]));
    expect(find.byKey(const ValueKey<String>('route 0')), findsOneWidget);
    controller.jumpToPage(1);
    final Future<void> animation = controller.animateToPage(
      2,
      duration: const Duration(milliseconds: 300),
      curve: Curves.ease,
    );
    await tester.pumpWidget(view(<int>[1, 0, 2]));
    await tester.pumpAndSettle();
    await animation;
    await tester.pumpWidget(view(<int>[0, 1, 2]));
    expect(controller.page, 2);
    expect(find.byKey(const ValueKey<String>('route 2')), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('route 0'), skipOffstage: false), findsNothing);
    expect(find.byKey(const ValueKey<String>('route 1'), skipOffstage: false), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

class PageRoutePage extends Page<void> {
  const PageRoutePage(this.number);

  final int number;

  @override
  Route<void> createRoute(BuildContext context) {
    return PageRouteBuilder<void>(
      settings: this,
      pageBuilder: (BuildContext context, Animation<double> _, Animation<double> _) {
        return SizedBox.expand(key: ValueKey<String>('route ${number}'));
      },
    );
  }
}
