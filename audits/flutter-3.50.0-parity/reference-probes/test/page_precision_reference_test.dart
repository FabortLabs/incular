import 'package:flutter/painting.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Animated last page retains natural size at fractional width', (
    tester,
  ) async {
    final controller = PageController();
    addTearDown(controller.dispose);
    const width = 411.42857142857144;
    const last = ValueKey<String>('last');
    const style = TextStyle(
      color: Color(0xD0FF0000),
      fontFamily: 'monospace',
      fontSize: 48,
      fontWeight: FontWeight.w900,
      decoration: TextDecoration.underline,
      decorationColor: Color(0xFFFFFF00),
      decorationStyle: TextDecorationStyle.double,
    );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: DefaultTextStyle(
          style: style,
          child: ScrollConfiguration(
            behavior: const ScrollBehavior().copyWith(overscroll: false),
            child: Center(
              child: SizedBox(
                width: width,
                child: PageView(
                  controller: controller,
                  physics: const PageScrollPhysics().applyTo(
                    const ClampingScrollPhysics(),
                  ),
                  children: const [
                    Center(child: Text('First Page')),
                    Center(child: Text('Second Page')),
                    Center(key: last, child: Text('Third Page')),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );

    final view = tester.getRect(find.byType(PageView));
    final completion = controller.animateToPage(
      2,
      duration: const Duration(milliseconds: 300),
      curve: Curves.ease,
    );
    await tester.pumpAndSettle();
    await completion;
    final finalPage = tester.getRect(find.byKey(last));
    expect(controller.page, 2);
    expect(controller.offset, closeTo(2 * width, 1e-10));
    expect(finalPage.left, closeTo(view.left, 1e-10));
    expect(finalPage.right, closeTo(view.right, 1e-10));
    expect(finalPage.height, view.height);
    expect(
      tester.getCenter(find.text('Third Page')).dx,
      closeTo(view.center.dx, 1e-10),
    );
    final text = tester.renderObject(find.text('Third Page'));
    final transform = text.getTransformTo(null);
    expect(transform.entry(0, 0), 1);
    expect(transform.entry(1, 1), 1);
    expect(transform.entry(0, 1), 0);
    expect(transform.entry(1, 0), 0);
  });
}
