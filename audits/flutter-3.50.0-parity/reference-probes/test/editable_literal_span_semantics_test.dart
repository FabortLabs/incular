// Authored behavior probe: literal selection spans on read-only EditableText.
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Controller extends TextEditingController {
  _Controller(this.tap) : super(text: 'AB');

  final TapGestureRecognizer tap;
  String alias = 'Open help';

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) => TextSpan(
    style: style,
    children: [
      const TextSpan(text: 'A'),
      TextSpan(text: 'B', semanticsLabel: alias, spellOut: true, recognizer: tap),
    ],
  );
}

void main() {
  for (final platform in [TargetPlatform.linux, TargetPlatform.macOS]) {
    testWidgets('read-only literal value and actions on ${platform.name}', (tester) async {
      final handle = tester.ensureSemantics();
      int taps = 0;
      final tap = TapGestureRecognizer()..onTap = () => taps++;
      final controller = _Controller(tap);
      final focus = FocusNode();
      addTearDown(focus.dispose);
      addTearDown(controller.dispose);
      addTearDown(tap.dispose);

      Future<void> mount() => tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 100,
              child: EditableText(
                controller: controller,
                focusNode: focus,
                readOnly: true,
                style: const TextStyle(fontFamily: 'Ahem', fontSize: 10, height: 1),
                cursorColor: const Color(0xff000000),
                backgroundCursorColor: const Color(0xff000000),
              ),
            ),
          ),
        ),
      );
      RenderEditable editable() =>
          tester.state<EditableTextState>(find.byType(EditableText)).renderEditable;
      SemanticsNode editableNode() => editable().debugSemantics!;
      Iterable<SemanticsNode> descendants(SemanticsNode node) sync* {
        yield node;
        final children = <SemanticsNode>[];
        node.visitChildren((child) {
          children.add(child);
          return true;
        });
        for (final child in children) {
          yield* descendants(child);
        }
      }

      List<SemanticsNode> parts() {
        final result = <SemanticsNode>[];
        editableNode().visitChildren((child) {
          result.add(child);
          return true;
        });
        return result;
      }

      await mount();
      if (platform == TargetPlatform.macOS) {
        final branch = descendants(tester.getSemantics(find.byType(EditableText))).toList();
        final node = branch.singleWhere(
          (node) => node.getSemanticsData().hasFlag(ui.SemanticsFlag.isTextField),
        );
        expect(node.value, 'AOpen help');
        expect(node.getSemanticsData().hasFlag(ui.SemanticsFlag.isTextField), isTrue);
        expect(
          branch.where((node) => node.getSemanticsData().hasFlag(ui.SemanticsFlag.isLink)),
          isEmpty,
        );
        expect(branch.where((node) => node.label == 'Open help'), isEmpty);
        expect(
          node.getSemanticsData().attributedValue.attributes.single.range,
          const TextRange(start: 1, end: 10),
        );
        expect(taps, 0);
      } else {
        expect(editableNode().value, isEmpty);
        final children = parts();
        expect(children.map((child) => child.label), ['A', 'Open help']);
        final action = children.last.getSemanticsData();
        expect(action.hasFlag(ui.SemanticsFlag.isLink), isTrue);
        expect(action.hasAction(ui.SemanticsAction.tap), isTrue);
        final painted = editable()
            .getBoxesForSelection(const TextSelection(baseOffset: 1, extentOffset: 2))
            .single;
        expect(
          children.last.rect,
          Rect.fromLTRB(
            painted.left.floorToDouble() - 4,
            painted.top.floorToDouble() - 4,
            painted.right.ceilToDouble() + 4,
            painted.bottom.ceilToDouble() + 4,
          ),
        );
        expect(action.attributedLabel.attributes.single.range, const TextRange(start: 0, end: 9));
        tester.binding.pipelineOwner.semanticsOwner!.performAction(
          children.last.id,
          ui.SemanticsAction.tap,
        );
        expect(taps, 1);
        final oldId = children.last.id;
        controller.alias = 'Help page';
        await mount();
        expect(parts().last.id, oldId);
        expect(parts().last.label, 'Help page');
      }
      expect(controller.text, 'AB');
      handle.dispose();
    }, variant: TargetPlatformVariant({platform}));
  }
}
