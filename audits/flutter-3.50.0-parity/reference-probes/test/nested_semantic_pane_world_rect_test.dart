import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

List<SemanticsNode> allNodes(SemanticsNode root) {
  final nodes = <SemanticsNode>[root];
  root.visitChildren((child) {
    nodes.addAll(allNodes(child));
    return true;
  });
  return nodes;
}

Rect globalRect(SemanticsNode node) {
  Matrix4 transform = node.transform ?? Matrix4.identity();
  for (
    SemanticsNode? parent = node.parent;
    parent != null;
    parent = parent.parent
  ) {
    if (parent.transform != null) {
      transform = parent.transform!.multiplied(transform);
    }
  }
  return MatrixUtils.transformRect(transform, node.rect);
}

void main() {
  testWidgets(
    'Nested semantic panes stay clipped while hidden rows scroll into view',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const ui.Size(800, 600);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final semantics = tester.ensureSemantics();
      try {
        final outer = ScrollController();
        addTearDown(outer.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: SingleChildScrollView(
              controller: outer,
              child: ListView(
                shrinkWrap: true,
                children: List.generate(
                  50,
                  (i) => Semantics(
                    label: 'row $i',
                    child: const SizedBox(height: 16),
                  ),
                ),
              ),
            ),
          ),
        );
        final owner = tester.binding.pipelineOwner.semanticsOwner!;
        final all = allNodes(owner.rootSemanticsNode!);
        final pane = all.singleWhere(
          (node) => node.getSemanticsData().scrollExtentMax == 0,
        );
        final boundary = pane.parent!;
        final hidden = all
            .where(
              (node) =>
                  node.getSemanticsData().label.startsWith('row ') &&
                  node.getSemanticsData().flagsCollection.isHidden,
            )
            .toList();
        final first = all.singleWhere(
          (node) => node.getSemanticsData().label == 'row 0',
        );
        expect(hidden.length, greaterThanOrEqualTo(3));
        const view = Rect.fromLTWH(0, 0, 800, 600);
        expect(globalRect(pane), view);
        expect(globalRect(boundary), view);
        final targets = [
          hidden.last,
          hidden.first,
          first,
          hidden[hidden.length ~/ 2],
        ];
        final reference = [(49, 200.0), (38, 200.0), (0, 0.0), (44, 120.0)];
        for (var index = 0; index < targets.length; index++) {
          final target = targets[index];
          final (row, offset) = reference[index];
          expect(target.getSemanticsData().label, 'row $row');
          owner.performAction(target.id, ui.SemanticsAction.showOnScreen);
          await tester.pumpAndSettle();
          expect(outer.offset, offset);
          expect(globalRect(pane), view);
          expect(globalRect(boundary), view);
          expect(
            globalRect(target),
            Rect.fromLTWH(0, row * 16 - offset, 800, 16),
          );
          expect(target.getSemanticsData().flagsCollection.isHidden, isFalse);
        }
      } finally {
        semantics.dispose();
      }
    },
  );
}
