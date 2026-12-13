import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Equal but distinct shape borders do not invalidate physical paint',
    (tester) async {
      final firstBorder = CircleBorder();
      final equalBorder = CircleBorder();
      expect(identical(firstBorder, equalBorder), isFalse);
      final using = ValueNotifier(
        ShapeBorderClipper(
          shape: firstBorder,
          textDirection: TextDirection.ltr,
        ),
      );
      addTearDown(using.dispose);
      const key = ValueKey('physical');
      await tester.pumpWidget(
        Center(
          child: SizedBox(
            width: 200,
            height: 100,
            child: ValueListenableBuilder<ShapeBorderClipper>(
              valueListenable: using,
              builder: (_, value, child) => PhysicalShape(
                key: key,
                clipper: value,
                color: const Color(0xffff00ff),
                child: child,
              ),
              child: const SizedBox.expand(),
            ),
          ),
        ),
      );
      final surface = tester.renderObject<RenderPhysicalShape>(find.byKey(key));

      final equal = ShapeBorderClipper(
        shape: equalBorder,
        textDirection: TextDirection.ltr,
      );
      expect(equal.shouldReclip(using.value), isFalse);
      using.value = equal;
      await tester.pump(Duration.zero, EnginePhase.layout);
      expect(tester.renderObject(find.byKey(key)), same(surface));
      expect(surface.debugNeedsPaint, isFalse);

      final different = const ShapeBorderClipper(
        shape: StadiumBorder(),
        textDirection: TextDirection.ltr,
      );
      expect(different.shouldReclip(equal), isTrue);
      expect(
        const ShapeBorderClipper(
          shape: StadiumBorder(),
          textDirection: TextDirection.rtl,
        ).shouldReclip(different),
        isTrue,
      );
      using.value = different;
      await tester.pump(Duration.zero, EnginePhase.layout);
      expect(surface.debugNeedsPaint, isTrue);
      await tester.pump();
    },
  );
}
