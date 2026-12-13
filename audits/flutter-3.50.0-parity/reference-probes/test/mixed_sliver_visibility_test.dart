// Geometry witness for widgets/slivers_test.dart's "Multiple grids and lists".
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('mixed sliver drag publishes the exact geometry and visible rows', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    const port = ValueKey<String>('mixed viewport');
    await tester.pumpWidget(
      Center(
        child: SizedBox(
          width: 44.4,
          height: 60,
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              key: port,
              controller: controller,
              slivers: <Widget>[
                SliverList.list(children: const <Widget>[
                  SizedBox(height: 22.2, child: Text('TOP')),
                  SizedBox(height: 22.2),
                  SizedBox(height: 22.2),
                ]),
                SliverFixedExtentList.list(
                  itemExtent: 22.2,
                  children: const <Widget>[SizedBox(), Text('A'), SizedBox()],
                ),
                SliverGrid.list(
                  gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(crossAxisCount: 2),
                  children: const <Widget>[SizedBox(), Text('B'), SizedBox()],
                ),
                SliverList.list(children: const <Widget>[
                  SizedBox(height: 22.2),
                  SizedBox(height: 22.2),
                  SizedBox(height: 22.2, child: Text('BOTTOM')),
                ]),
              ],
            ),
          ),
        ),
      ),
    );
    final gesture = await tester.startGesture(const Offset(400, 300));
    const labels = <String>['TOP', 'A', 'B', 'BOTTOM'];
    final viewport = tester.getRect(find.byKey(port));
    expect(viewport, const Rect.fromLTRB(377.8, 270, 422.2, 330));
    const pixels = <double>[0, 70, 140, 184.2];
    const gridTop = <double>[403.2, 333.2, 263.2, 219];
    for (int step = 0; step < 4; step++) {
      if (step > 0) {
        await gesture.moveBy(const Offset(0, -70));
        await tester.pump();
      }
      expect(controller.offset, closeTo(pixels[step], 1e-9));
      final grid = tester.getRect(find.text('B', skipOffstage: false));
      expect(grid.top, closeTo(gridTop[step], 1e-9));
      expect(grid.height, closeTo(22.2, 1e-9));
      final visible = labels.where((label) => find.text(label).evaluate().isNotEmpty);
      expect(visible, <String>[labels[step]]);
    }
    await gesture.cancel();
  });
}
