import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

typedef _Wrap = RenderProxyBox Function(RenderBox child);
const _bounds = BoxConstraints(maxWidth: 101, maxHeight: 117);
const _baseline = TextBaseline.alphabetic;

RenderParagraph _paragraph() => RenderParagraph(
  const TextSpan(text: 'Baseline audit', style: TextStyle(fontSize: 19)),
  textDirection: TextDirection.ltr,
);

class _RawBox extends LeafRenderObjectWidget {
  const _RawBox(this.box);
  final RenderBox box;

  @override
  RenderBox createRenderObject(BuildContext context) => box;
}

class _ActualBaselineProbe extends RenderProxyBox {
  _ActualBaselineProbe(super.child);
  double? observed;

  @override
  void performLayout() {
    super.performLayout();
    observed = child!.getDistanceToBaseline(_baseline, onlyReal: true);
  }
}

void main() {
  for (final (name, wrap) in <(String, _Wrap)>[
    (
      'mask',
      (child) => RenderShaderMask(
        child: child,
        shaderCallback: (bounds) => ui.Gradient.linear(
          bounds.topLeft,
          bounds.bottomRight,
          const [Color(0xffffffff), Color(0xff777777)],
        ),
      ),
    ),
    (
      'translation',
      (child) => RenderFractionalTranslation(
        translation: const Offset(0.25, 0.75),
        child: child,
      ),
    ),
    (
      'annotation',
      (child) =>
          RenderAnnotatedRegion<int>(value: 7, sized: false, child: child),
    ),
    ('leader', (child) => RenderLeaderLayer(link: LayerLink(), child: child)),
    (
      'hidden follower',
      (child) => RenderFollowerLayer(
        link: LayerLink(),
        showWhenUnlinked: false,
        offset: const Offset(13, 57),
        child: child,
      ),
    ),
  ]) {
    testWidgets('$name preserves child measurement', (tester) async {
      final child = _paragraph();
      final proxy = wrap(child);
      expect(proxy.getMinIntrinsicWidth(50), child.getMinIntrinsicWidth(50));
      expect(proxy.getMaxIntrinsicWidth(50), child.getMaxIntrinsicWidth(50));
      expect(proxy.getMinIntrinsicHeight(50), child.getMinIntrinsicHeight(50));
      expect(proxy.getMaxIntrinsicHeight(50), child.getMaxIntrinsicHeight(50));
      expect(proxy.getDryLayout(_bounds), child.getDryLayout(_bounds));
      final dryBaseline = child.getDryBaseline(_bounds, _baseline);
      expect(dryBaseline, isNotNull);
      expect(proxy.getDryBaseline(_bounds, _baseline), dryBaseline);
      expect(proxy.hasSize, false);
      expect(child.hasSize, false);
      final bare = _ActualBaselineProbe(_paragraph());
      final wrapped = _ActualBaselineProbe(proxy);
      await tester.pumpWidget(
        Column(
          children: [
            SizedBox(width: 101, height: 117, child: _RawBox(bare)),
            SizedBox(width: 101, height: 117, child: _RawBox(wrapped)),
          ],
        ),
      );
      expect(proxy.size, child.size);
      expect(bare.observed, isNotNull);
      expect(wrapped.observed, bare.observed);
    });
  }
}
