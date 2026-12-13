import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class IndependentStretchBehavior extends ScrollBehavior {
  const IndependentStretchBehavior();

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => StretchingOverscrollIndicator(
    axisDirection: details.direction,
    clipBehavior: details.decorationClipBehavior!,
    child: child,
  );
}

void main() {
  testWidgets(
    'grid stretch chooses the pulled axis clip independently of the viewport',
    (tester) async {
      final horizontal = ScrollController();
      final vertical = ScrollController();
      addTearDown(horizontal.dispose);
      addTearDown(vertical.dispose);

      Future<void> mount(Size mediaSize) async {
        await tester.pumpWidget(
          MediaQuery(
            data: MediaQueryData(size: mediaSize),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: ScrollConfiguration(
                behavior: const IndependentStretchBehavior(),
                child: Center(
                  child: SizedBox(
                    width: 320,
                    height: 260,
                    child: TwoDimensionalScrollable(
                      horizontalDetails: ScrollableDetails.horizontal(
                        controller: horizontal,
                        decorationClipBehavior: Clip.antiAlias,
                      ),
                      verticalDetails: ScrollableDetails.vertical(
                        controller: vertical,
                        decorationClipBehavior: Clip.antiAliasWithSaveLayer,
                      ),
                      viewportBuilder: (_, verticalOffset, horizontalOffset) =>
                          LayoutBuilder(
                            builder: (_, constraints) {
                              horizontalOffset.applyViewportDimension(
                                constraints.maxWidth,
                              );
                              verticalOffset.applyViewportDimension(
                                constraints.maxHeight,
                              );
                              horizontalOffset.applyContentDimensions(0, 500);
                              verticalOffset.applyContentDimensions(0, 500);
                              return const ColoredBox(
                                color: Color(0xff122850),
                                child: SizedBox.expand(),
                              );
                            },
                          ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      }

      (num, Clip) effect(Axis axis) {
        final element = tester.element(
          find.byWidgetPredicate((w) => w is StretchEffect && w.axis == axis),
        );
        return (
          (element.widget as StretchEffect).stretchStrength,
          element.findAncestorWidgetOfExactType<ClipRect>()!.clipBehavior,
        );
      }

      for (final mediaSize in [const Size(800, 600), const Size(320, 260)]) {
        await mount(mediaSize);
        expect(effect(Axis.horizontal), (0, Clip.none));
        expect(effect(Axis.vertical), (0, Clip.none));
        for (final (axis, delta, activeClip) in [
          (Axis.horizontal, const Offset(80, 0), Clip.antiAlias),
          (Axis.vertical, const Offset(0, 80), Clip.antiAliasWithSaveLayer),
        ]) {
          final other = axis == Axis.horizontal
              ? Axis.vertical
              : Axis.horizontal;
          final touch = await tester.startGesture(const Offset(400, 300));
          await touch.moveBy(delta / 2);
          await tester.pump(const Duration(milliseconds: 20));
          await touch.moveBy(delta / 2);
          await tester.pump(const Duration(milliseconds: 20));
          final (strength, clip) = effect(axis);
          expect(strength, isNonZero);
          expect(clip, mediaSize.width == 800 ? activeClip : Clip.none);
          expect(effect(other), (0, Clip.none));
          expect((horizontal.offset, vertical.offset), (0.0, 0.0));
          await touch.up();
          await tester.pumpAndSettle();
          expect(effect(axis), (0, Clip.none));
          expect(effect(other), (0, Clip.none));
        }
      }
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
