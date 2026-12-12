import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart' show MatrixUtils;
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Rect globalBounds(SemanticsNode node) {
  var bounds = node.rect;
  for (
    SemanticsNode? current = node;
    current != null;
    current = current.parent
  ) {
    final transform = current.transform;
    if (transform != null) {
      bounds = MatrixUtils.transformRect(transform, bounds);
    }
  }
  return bounds;
}

void main() {
  testWidgets(
    'a pinned header and its exposed row receive separate semantic taps',
    (WidgetTester tester) async {
      final SemanticsHandle semantics = tester.ensureSemantics();
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(800, 600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final ScrollController position = ScrollController(
        initialScrollOffset: 150,
      );
      addTearDown(position.dispose);
      final List<String> calls = <String>[];
      const ValueKey<String> headerKey = ValueKey<String>('header');
      const ValueKey<String> rowKey = ValueKey<String>('row zero');

      try {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              controller: position,
              slivers: <Widget>[
                SliverPersistentHeader(
                  pinned: true,
                  delegate: _PinnedHeader(headerKey, () => calls.add('header')),
                ),
                SliverList.list(
                  children: <Widget>[
                    Semantics(
                      key: rowKey,
                      container: true,
                      label: 'row zero',
                      onTap: () => calls.add('row zero'),
                      child: const SizedBox(height: 200),
                    ),
                    ...List<Widget>.filled(9, const SizedBox(height: 200)),
                  ],
                ),
              ],
            ),
          ),
        );
        expect(position.offset, 150);
        final SemanticsNode header = tester.getSemantics(find.byKey(headerKey));
        final SemanticsNode row = tester.getSemantics(find.byKey(rowKey));
        final Rect headerBounds = globalBounds(header);
        final Rect rowBounds = globalBounds(row);
        expect(headerBounds, const Rect.fromLTRB(0, 0, 800, 56));
        expect(rowBounds, const Rect.fromLTRB(0, 56, 800, 150));
        final SemanticsOwner owner =
            tester.binding.pipelineOwner.semanticsOwner!;
        owner.performActionAt(const Offset(20, 25), SemanticsAction.tap);
        expect(calls, <String>['header']);
        owner.performActionAt(const Offset(20, 80), SemanticsAction.tap);
        expect(calls, <String>['header', 'row zero']);
        owner.performActionAt(const Offset(800, 80), SemanticsAction.tap);
        expect(calls, <String>['header', 'row zero']);
      } finally {
        semantics.dispose();
      }
    },
  );
}

class _PinnedHeader extends SliverPersistentHeaderDelegate {
  _PinnedHeader(this.headerKey, this.tap);

  final Key headerKey;
  final VoidCallback tap;

  @override
  double get minExtent => 56;

  @override
  double get maxExtent => 100;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) {
    return Semantics(
      key: headerKey,
      container: true,
      label: 'header',
      onTap: tap,
      child: const SizedBox.expand(),
    );
  }

  @override
  bool shouldRebuild(_PinnedHeader oldDelegate) =>
      headerKey != oldDelegate.headerKey || tap != oldDelegate.tap;
}
