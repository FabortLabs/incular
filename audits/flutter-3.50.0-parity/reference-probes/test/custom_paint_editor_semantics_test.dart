import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _AnnotationPainter extends CustomPainter {
  const _AnnotationPainter(this.annotation);

  final String? annotation;

  @override
  void paint(Canvas canvas, Size size) {}

  @override
  bool shouldRepaint(_AnnotationPainter oldDelegate) => false;

  @override
  bool shouldRebuildSemantics(_AnnotationPainter oldDelegate) =>
      (oldDelegate.annotation != null) != (annotation != null);

  @override
  SemanticsBuilderCallback? get semanticsBuilder => annotation != null
      ? (size) => <CustomPainterSemantics>[
          CustomPainterSemantics(
            rect: Rect.fromLTWH(1, 1, 14, 8),
            properties: SemanticsProperties(
              label: annotation!,
              textDirection: TextDirection.ltr,
            ),
          ),
        ]
      : null;
}

void main() {
  for (final paired in <bool>[false, true]) {
    testWidgets(
      'semantics toggle keeps an active editor mounted (paired=$paired)',
      (tester) async {
        final focus = FocusNode();
        final text = TextEditingController(text: 'draft');
        addTearDown(focus.dispose);
        addTearDown(text.dispose);
        Future<void> mount(String? annotated) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: DefaultTextEditingShortcuts(
              child: Center(
                child: SizedBox(
                  width: 200,
                  height: 36,
                  child: CustomPaint(
                    painter: _AnnotationPainter(annotated),
                    foregroundPainter: paired
                        ? const _AnnotationPainter(null)
                        : null,
                    child: EditableText(
                      controller: text,
                      focusNode: focus,
                      style: const TextStyle(
                        fontSize: 14,
                        color: Color(0xFF000000),
                      ),
                      cursorColor: const Color(0xFF000000),
                      backgroundCursorColor: const Color(0xFFFFFFFF),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        String? paintedRegion() {
          String? found;
          bool visit(SemanticsNode node) {
            if (node.label.startsWith('Painted control')) {
              found = node.label;
              return false;
            }
            node.visitChildren(visit);
            return found == null;
          }

          visit(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
          );
          return found;
        }

        await mount(null);
        final finder = find.byType(EditableText);
        final element = tester.element(finder);
        final state = tester.state<EditableTextState>(finder);
        final render = state.renderEditable;
        final originalRect = tester.getRect(finder);
        await tester.tap(finder);
        await tester.pump();
        expect(focus.hasPrimaryFocus, isTrue);
        const selection = TextSelection(baseOffset: 1, extentOffset: 3);
        text.selection = selection;
        await tester.pump();
        tester.testTextInput.log.clear();

        for (final annotated in <String?>[
          'Painted control A',
          null,
          'Painted control B',
        ]) {
          await mount(annotated);
          expect(paintedRegion(), annotated);
          expect(tester.element(finder), same(element));
          expect(state.renderEditable, same(render));
          expect(tester.getRect(finder), originalRect);
          expect(focus.hasPrimaryFocus, isTrue);
          expect(text.selection, selection);
          expect(
            tester.testTextInput.log.map((call) => call.method),
            isNot(contains('TextInput.setClient')),
          );
          expect(
            tester.testTextInput.log.map((call) => call.method),
            isNot(contains('TextInput.clearClient')),
          );
        }
        await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
        await tester.pump();
        expect(text.text, 'dft');
        expect(text.selection, const TextSelection.collapsed(offset: 1));
      },
    );
  }
}
