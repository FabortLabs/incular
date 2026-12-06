import 'dart:typed_data';
import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

typedef _Log = void Function(String, Object?);

class _Editor extends SingleChildRenderObjectWidget {
  const _Editor(this.log, this.blocked)
    : super(child: const SizedBox(width: 25, height: 20));

  final _Log? log;
  final bool blocked;

  @override
  _RenderEditor createRenderObject(BuildContext context) =>
      _RenderEditor(log, blocked);

  @override
  void updateRenderObject(BuildContext context, _RenderEditor renderObject) {
    renderObject
      ..log = log
      ..blocked = blocked
      ..markNeedsSemanticsUpdate();
  }
}

class _RenderEditor extends RenderProxyBox {
  _RenderEditor(this.log, this.blocked);

  _Log? log;
  bool blocked;

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    config
      ..label = 'custom editor'
      ..textDirection = TextDirection.ltr
      ..isBlockingUserActions = blocked;
    if (log case final _Log record) {
      config.onSetText = (value) => record('text', value);
      config.onSetSelection = (value) =>
          record('selection', (value.baseOffset, value.extentOffset));
      config.onMoveCursorForwardByCharacter = (extend) =>
          record('next character', extend);
      config.onMoveCursorBackwardByCharacter = (extend) =>
          record('previous character', extend);
      config.onMoveCursorForwardByWord = (extend) =>
          record('next word', extend);
      config.onMoveCursorBackwardByWord = (extend) =>
          record('previous word', extend);
      config.onScrollToOffset = (point) =>
          record('scroll', (point.dx, point.dy));
    }
  }
}

void main() {
  testWidgets(
    'merged editing actions route payloads to current unblocked controls',
    (tester) async {
      final handle = tester.ensureSemantics();
      try {
        final owner = tester.binding.pipelineOwner.semanticsOwner!;
        final calls = <(int, String, Object?)>[];
        int? id;
        for (final (version, active, blocked) in [
          (1, true, false),
          (2, true, false),
          (3, true, true),
          (4, false, false),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: MergeSemantics(
                child: Row(
                  children: [
                    Semantics(
                      label: 'group',
                      child: const SizedBox(width: 25, height: 20),
                    ),
                    _Editor(
                      active
                          ? (action, value) =>
                                calls.add((version, action, value))
                          : null,
                      blocked,
                    ),
                  ],
                ),
              ),
            ),
          );
          final node = tester.getSemantics(find.byType(MergeSemantics));
          id ??= node.id;
          expect(node.id, id);
          final data = node.getSemanticsData();
          expect(data.label, 'group\ncustom editor');
          for (final (action, args) in <(SemanticsAction, Object)>[
            (SemanticsAction.setText, 'a🦀b'),
            (
              SemanticsAction.setSelection,
              <String, int>{'base': 3, 'extent': 1},
            ),
            (SemanticsAction.moveCursorForwardByCharacter, true),
            (SemanticsAction.moveCursorBackwardByCharacter, false),
            (SemanticsAction.moveCursorForwardByWord, false),
            (SemanticsAction.moveCursorBackwardByWord, true),
            (
              SemanticsAction.scrollToOffset,
              Float64List.fromList([123.000000001, -37.123456789]),
            ),
          ]) {
            expect(
              data.hasAction(action),
              active && !blocked,
              reason: '$action',
            );
            owner.performAction(node.id, action, args);
          }
        }

        expect(calls, [
          for (final version in [1, 2]) ...[
            (version, 'text', 'a🦀b'),
            (version, 'selection', (3, 1)),
            (version, 'next character', true),
            (version, 'previous character', false),
            (version, 'next word', false),
            (version, 'previous word', true),
            (version, 'scroll', (123.000000001, -37.123456789)),
          ],
        ]);
      } finally {
        handle.dispose();
      }
    },
  );
}
