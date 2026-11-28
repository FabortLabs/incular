import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'tagged autofill preserves a collapsed interior UTF-16 position',
    (tester) async {
      final active = TextEditingController(text: 'active');
      final peer = TextEditingController(text: 'peer');
      final activeFocus = FocusNode();
      final peerFocus = FocusNode();
      addTearDown(active.dispose);
      addTearDown(peer.dispose);
      addTearDown(activeFocus.dispose);
      addTearDown(peerFocus.dispose);
      Widget field(
        TextEditingController controller,
        FocusNode focus,
        String hint,
      ) {
        return EditableText(
          controller: controller,
          focusNode: focus,
          style: const TextStyle(fontFamily: 'FlutterTest'),
          cursorColor: const Color(0xff000000),
          backgroundCursorColor: const Color(0xff666666),
          autofillHints: [hint],
        );
      }

      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: AutofillGroup(
              child: Column(
                children: [
                  field(active, activeFocus, AutofillHints.name),
                  field(peer, peerFocus, AutofillHints.email),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.showKeyboard(find.byType(EditableText).first);
      expect(activeFocus.hasPrimaryFocus, isTrue);
      final tag = tester
          .state<EditableTextState>(find.byType(EditableText).last)
          .autofillId;
      final message = const JSONMethodCodec().encodeMethodCall(
        MethodCall('TextInputClient.updateEditingStateWithTag', [
          -1,
          {
            tag: {
              'text': 'a🦄z',
              'selectionBase': 2,
              'selectionExtent': 2,
              'selectionAffinity': 'TextAffinity.upstream',
              'selectionIsDirectional': false,
              'composingBase': -1,
              'composingExtent': -1,
            },
          },
        ]),
      );
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'flutter/textinput',
        message,
        (_) {},
      );
      await tester.pump();
      expect(peer.text, 'a🦄z');
      expect(
        peer.selection,
        const TextSelection.collapsed(
          offset: 2,
          affinity: TextAffinity.upstream,
        ),
      );
      expect(peerFocus.hasFocus, isFalse);
      expect(activeFocus.hasPrimaryFocus, isTrue);
      expect(active.text, 'active');
    },
  );
}
