import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Counts {
  int entries = 0;
  int actual = 0;
}

class _Box extends LeafRenderObjectWidget {
  const _Box(this.counts, {required super.key});
  final _Counts counts;

  @override
  _RenderBox createRenderObject(BuildContext context) => _RenderBox(counts);
}

class _RenderBox extends RenderBox {
  _RenderBox(this.counts);
  final _Counts counts;

  @override
  void layout(Constraints constraints, {bool parentUsesSize = false}) {
    counts.entries++;
    super.layout(constraints, parentUsesSize: parentUsesSize);
  }

  @override
  void performLayout() {
    counts.actual++;
    size = constraints.constrain(const Size(20, 20));
  }
}

void main() {
  testWidgets(
    'moving keyed row children reenters layout but skips cached actual work',
    (tester) async {
      final counters = [_Counts(), _Counts()];
      final first = _Box(counters[0], key: const ValueKey('first'));
      final second = _Box(counters[1], key: const ValueKey('second'));
      Widget scene(List<Widget> children, double height) => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 100,
            height: height,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: children,
            ),
          ),
        ),
      );

      await tester.pumpWidget(scene([first, second], 40));
      final a = find.byKey(first.key!);
      final b = find.byKey(second.key!);
      final initial = [tester.renderObject(a), tester.renderObject(b)];
      expect(counters.map((c) => (c.entries, c.actual)), [(1, 1), (1, 1)]);
      await tester.pump();
      expect(counters.map((c) => (c.entries, c.actual)), [(1, 1), (1, 1)]);

      await tester.pumpWidget(scene([second, first], 40));
      expect(counters.map((c) => (c.entries, c.actual)), [(2, 1), (2, 1)]);
      expect(tester.getRect(a).left - tester.getRect(b).left, 20);
      expect(tester.renderObject(a), same(initial[0]));
      expect(tester.renderObject(b), same(initial[1]));
      await tester.pump();
      expect(counters.map((c) => (c.entries, c.actual)), [(2, 1), (2, 1)]);

      await tester.pumpWidget(scene([second, first], 60));
      expect(counters.map((c) => (c.entries, c.actual)), [(3, 2), (3, 2)]);
      expect(tester.getSize(a), const Size(20, 60));
      expect(tester.getSize(b), const Size(20, 60));
      expect(tester.renderObject(a), same(initial[0]));
      expect(tester.renderObject(b), same(initial[1]));
    },
  );
}
