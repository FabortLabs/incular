import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Live Text defaults reach the system menu wire only for an eligible caret',
    (WidgetTester tester) async {
      final oldPlatform = debugDefaultTargetPlatformOverride;
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      addTearDown(() => debugDefaultTargetPlatformOverride = oldPlatform);
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final shown = <List<dynamic>>[];
      var cameraAvailable = false;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'ContextMenu.showSystemContextMenu') {
          shown.add(
            (call.arguments as Map<String, dynamic>)['items'] as List<dynamic>,
          );
        }
        return switch (call.method) {
          'LiveText.isLiveTextInputAvailable' => cameraAvailable,
          'Clipboard.hasStrings' => <String, bool>{'value': true},
          _ => null,
        };
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );

      for (final available in <bool>[false, true]) {
        cameraAvailable = available;
        final value = TextEditingController(text: 'one two');
        final focus = FocusNode();
        final field = GlobalKey<EditableTextState>();
        await tester.pumpWidget(
          WidgetsApp(
            color: const Color(0xffffffff),
            onGenerateRoute: (_) => PageRouteBuilder<void>(
              pageBuilder: (_, _, _) => Align(
                alignment: Alignment.topLeft,
                child: SizedBox(
                  width: 400,
                  child: EditableText(
                    key: field,
                    controller: value,
                    focusNode: focus,
                    style: const TextStyle(),
                    cursorColor: const Color(0xff0000ff),
                    backgroundCursorColor: const Color(0xff00ffff),
                    selectionControls: _NeutralHandles(),
                    toolbarOptions: ToolbarOptions.empty,
                  ),
                ),
              ),
            ),
          ),
        );
        focus.requestFocus();
        await tester.pump();
        final menu = SystemContextMenuController();
        for (final selection in <TextSelection>[
          const TextSelection.collapsed(offset: 3),
          const TextSelection(baseOffset: 0, extentOffset: 3),
        ]) {
          value.selection = selection;
          await tester.pump();
          const labels = DefaultWidgetsLocalizations();
          final items = SystemContextMenu.getDefaultItems(field.currentState!)
              .map((item) => item.getData(labels))
              .toList();
          shown.clear();
          await menu.showWithItems(const Rect.fromLTWH(20, 0, 0, 14), items);
          expect(shown, hasLength(1));
          final camera = shown.single.cast<Map<String, dynamic>>().where(
            (item) => item['type'] == 'captureTextFromCamera',
          );
          if (available && selection.isCollapsed) {
            expect(camera, hasLength(1));
            expect(camera.single.containsKey('title'), isFalse);
          } else {
            expect(camera, isEmpty);
          }
          expect(focus.hasPrimaryFocus, isTrue);
          expect(value.selection, selection);
          await menu.hide();
        }
        menu.dispose();
        await tester.pumpWidget(const SizedBox.shrink());
        value.dispose();
        focus.dispose();
      }
    },
  );
}

class _NeutralHandles extends TextSelectionControls
    with TextSelectionHandleControls {
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double height) =>
      Offset.zero;

  @override
  Size getHandleSize(double height) => Size.zero;

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double height, [
    VoidCallback? onTap,
  ]) => const SizedBox.shrink();
}
