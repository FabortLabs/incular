import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class DeferredPosition extends ScrollPositionWithSingleContext {
  DeferredPosition({required super.physics, required super.context});

  bool expose = false;
  bool _layingOut = false;

  @override
  bool get haveDimensions => (_layingOut || expose) && super.haveDimensions;

  @override
  bool applyContentDimensions(double min, double max) {
    _layingOut = true;
    try {
      return super.applyContentDimensions(min, max);
    } finally {
      _layingOut = false;
    }
  }
}

class DeferredController extends ScrollController {
  @override
  DeferredPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => DeferredPosition(physics: physics, context: context);

  @override
  DeferredPosition get position => super.position as DeferredPosition;
}

Iterable<SemanticsNode> walk(SemanticsNode root) sync* {
  yield root;
  final children = <SemanticsNode>[];
  root.visitChildren((SemanticsNode child) {
    children.add(child);
    return true;
  });
  for (final child in children) {
    yield* walk(child);
  }
}

void main() {
  testWidgets('Dimension readiness controls the real scroll semantics node', (
    WidgetTester tester,
  ) async {
    final handle = tester.ensureSemantics();
    final controller = DeferredController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView(
          controller: controller,
          itemExtent: 40,
          children: List<Widget>.generate(60, (i) => Text('$i')),
        ),
      ),
    );
    SemanticsNode scrollNode() => walk(
      tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
    ).singleWhere((n) => n.hasFlag(ui.SemanticsFlag.hasImplicitScrolling));

    final before = scrollNode();
    final id = before.id;
    expect(controller.position.maxScrollExtent, 1800);
    expect(before.getSemanticsData().scrollPosition, isNull);
    expect(before.getSemanticsData().scrollExtentMax, isNull);
    expect(
      before.getSemanticsData().hasAction(ui.SemanticsAction.scrollToOffset),
      isFalse,
    );
    expect(
      before.getSemanticsData().hasAction(ui.SemanticsAction.scrollUp),
      isTrue,
    );

    controller.position.expose = true;
    controller.jumpTo(40);
    await tester.pump();
    final after = scrollNode();
    expect(after.id, id);
    expect(after.getSemanticsData().scrollPosition, 40);
    expect(after.getSemanticsData().scrollExtentMax, 1800);
    expect(
      after.getSemanticsData().hasAction(ui.SemanticsAction.scrollToOffset),
      isTrue,
    );
    expect(
      after.getSemanticsData().hasAction(ui.SemanticsAction.scrollUp),
      isTrue,
    );
    handle.dispose();
  });
}
