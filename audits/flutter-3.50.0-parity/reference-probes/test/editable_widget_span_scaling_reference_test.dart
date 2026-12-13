import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class _QuadraticScaler extends TextScaler {
  const _QuadraticScaler();

  @override
  double scale(double fontSize) => fontSize * fontSize;

  @override
  double get textScaleFactor => throw UnimplementedError();
}

final class _InlineController extends TextEditingController {
  _InlineController(this.child) : super(text: 'A\u{fffc}B');

  final Widget child;

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) => TextSpan(
    text: 'A',
    style: style,
    children: [
      WidgetSpan(child: child, style: const TextStyle(fontSize: 10)),
      const TextSpan(text: 'B'),
    ],
  );
}

void main() {
  testWidgets('scaling inline editor content retains focus and selection', (
    tester,
  ) async {
    const key = ValueKey('embedded child');
    final controller = _InlineController(
      const SizedBox.square(key: key, dimension: 2),
    );
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    Future<void> mount(TextScaler scaler) => tester.pumpWidget(
      TestWidgetsApp(
        home: EditableText(
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontSize: 12),
          cursorColor: const Color(0xff000000),
          backgroundCursorColor: const Color(0xff555555),
          textScaler: scaler,
        ),
      ),
    );
    Size worldSize() {
      final box = tester.renderObject<RenderBox>(find.byKey(key));
      final delta =
          box.localToGlobal(Offset(box.size.width, box.size.height)) -
          box.localToGlobal(Offset.zero);
      return Size(delta.dx, delta.dy);
    }

    await mount(TextScaler.noScaling);
    focus.requestFocus();
    await tester.pump();
    const selection = TextSelection.collapsed(offset: 2);
    controller.selection = selection;
    final child = tester.element(find.byKey(key));
    expect(worldSize(), const Size(2, 2));

    await mount(const _QuadraticScaler());
    expect(focus.hasPrimaryFocus, isTrue);
    expect(controller.selection, selection);
    expect(tester.element(find.byKey(key)), same(child));
    expect(worldSize(), const Size(20, 20));
  });
}
