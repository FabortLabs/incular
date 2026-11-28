import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'paragraph selection color resolves explicit then ambient then neutral',
    (tester) async {
      final focus = FocusNode();
      addTearDown(focus.dispose);
      const amber = Color(0xafcc8800);
      const violet = Color(0x901144cc);
      Color? ambient;
      Color? explicit;
      final entry = OverlayEntry(
        builder: (_) => DefaultSelectionStyle(
          selectionColor: ambient,
          child: SelectableRegion(
            focusNode: focus,
            selectionControls: emptyTextSelectionControls,
            child: Text('1234567', selectionColor: explicit),
          ),
        ),
      );
      addTearDown(() {
        entry.remove();
        entry.dispose();
      });

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Overlay(initialEntries: [entry]),
        ),
      );
      Future<void> change(Color? a, Color? e) async {
        ambient = a;
        explicit = e;
        entry.markNeedsBuild();
        await tester.pump();
      }

      final paragraph = tester.renderObject<RenderParagraph>(
        find.byType(RichText),
      );
      final originalSize = paragraph.size;
      expect(paragraph.selectionColor, const Color(0x80808080));
      expect(paragraph.registrar, isNotNull);
      await change(amber, null);
      expect(
        tester.renderObject<RenderParagraph>(find.byType(RichText)),
        same(paragraph),
      );
      expect(paragraph.selectionColor, amber);
      await change(amber, violet);
      expect(paragraph.selectionColor, violet);
      expect(paragraph.size, originalSize);
      await change(null, null);
      expect(paragraph.selectionColor, const Color(0x80808080));
    },
  );
}
