import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a GridView Hero interpolates what an external header used to supply', (
    WidgetTester tester,
  ) async {
    final ui.Image image = (await tester.runAsync<ui.Image>(() async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      canvas.drawRect(const ui.Rect.fromLTWH(0, 0, 24, 24), ui.Paint());
      final picture = recorder.endRecording();
      try {
        return await picture.toImage(24, 24);
      } finally {
        picture.dispose();
      }
    }))!;
    addTearDown(image.dispose);

    final navigator = GlobalKey<NavigatorState>();
    final controller = HeroController();
    addTearDown(controller.dispose);
    const homeKey = ValueKey<String>('home image');
    const detailsKey = ValueKey<String>('details image');

    Widget page(bool home) => Align(
      alignment: Alignment.topLeft,
      child: Padding(
        padding: EdgeInsets.only(top: home ? 50 : 0),
        child: MediaQuery(
          data: MediaQueryData(
            padding: EdgeInsets.only(top: home ? 0 : 50),
            viewPadding: const EdgeInsets.only(top: 50),
          ),
          child: Hero(
            tag: 'grid image',
            curve: Curves.linear,
            child: GridView.count(
              crossAxisCount: 3,
              shrinkWrap: true,
              children: <Widget>[RawImage(image: image, key: home ? homeKey : detailsKey)],
            ),
          ),
        ),
      ),
    );

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: HeroControllerScope(
          controller: controller,
          child: Navigator(
            key: navigator,
            onGenerateRoute: (_) => PageRouteBuilder<void>(pageBuilder: (_, _, _) => page(true)),
          ),
        ),
      ),
    );

    void verify(Key key) {
      expect(find.byType(RawImage), findsOneWidget);
      expect(tester.getTopLeft(find.byKey(key)).dy, closeTo(50, 0.1));
    }

    verify(homeKey);
    navigator.currentState!.push<void>(PageRouteBuilder<void>(pageBuilder: (_, _, _) => page(false)));
    await tester.pump();
    verify(homeKey);
    await tester.pump(const Duration(milliseconds: 1));
    verify(detailsKey);
    for (final int duration in <int>[74, 75, 75, 77]) {
      await tester.pump(Duration(milliseconds: duration));
      verify(detailsKey);
    }

    navigator.currentState!.pop<void>();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 1));
    verify(homeKey);
    for (final int duration in <int>[74, 75, 75, 77]) {
      await tester.pump(Duration(milliseconds: duration));
      verify(homeKey);
    }
  });
}
