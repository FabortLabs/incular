import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _CacheClipper extends CustomClipper<Rect> {
  _CacheClipper();

  final List<Size> sizes = <Size>[];

  @override
  Rect getClip(Size size) {
    sizes.add(size);
    return Rect.fromLTWH(0, 0, size.width, size.height - 300);
  }

  @override
  bool shouldReclip(_CacheClipper oldClipper) => false;
}

void main() {
  testWidgets('An uncounted sliver gives its custom clipper the cached extent', (
    WidgetTester tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final clipper = _CacheClipper();
    final taps = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 300,
            height: 100,
            child: CustomScrollView(
              clipBehavior: Clip.none,
              controller: scroll,
              slivers: <Widget>[
                SliverClipRect(
                  clipper: clipper,
                  clipOverlap: ClipOverlapBehavior.none,
                  sliver: SliverList.builder(
                    itemBuilder: (BuildContext context, int index) => GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () => taps.add(index),
                      child: const SizedBox(height: 100),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );

    expect(clipper.sizes.last, const Size(300, 350));
    await tester.tapAt(const Offset(150, 25));
    await tester.tapAt(const Offset(150, 75));
    expect(taps, <int>[0]);

    scroll.jumpTo(200);
    await tester.pumpAndSettle();
    expect(clipper.sizes.last, const Size(300, 550));
    await tester.tapAt(const Offset(150, 25));
    await tester.tapAt(const Offset(150, 75));
    expect(taps, <int>[0, 2]);
  });
}
