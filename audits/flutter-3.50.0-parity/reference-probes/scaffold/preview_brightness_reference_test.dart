import 'package:flutter/widget_previews.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:widget_preview_scaffold/src/controls.dart';
import 'package:widget_preview_scaffold/src/widget_preview.dart';
import 'package:widget_preview_scaffold/src/widget_preview_rendering.dart';

import 'utils/widget_preview_scaffold_test_utils.dart';

final class _ObserveTheme extends PreviewThemeData {
  const _ObserveTheme();
  @override
  Widget apply(BuildContext context, Widget child) {
    final brightness = MediaQuery.platformBrightnessOf(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [Text('Theme: ${brightness.name}'), child],
    );
  }
}

void main() {
  testWidgets(
    'neutral preview brightness follows descriptor until overridden',
    (tester) async {
      final controller = FakeWidgetPreviewScaffoldController();
      const key = ValueKey('preview-reader');
      Future<void> configure(
        Brightness? configured,
        Brightness platform,
      ) async {
        await tester.pumpWidget(
          WidgetPreviewerWidgetScaffolding(
            platformBrightness: platform,
            child: WidgetPreviewWidget(
              controller: controller,
              preview: WidgetPreview.test(
                previewData: Preview(
                  brightness: configured,
                  theme: () => const _ObserveTheme(),
                ),
                builder: () => Builder(
                  key: key,
                  builder: (context) => Text(
                    'Child: ${MediaQuery.platformBrightnessOf(context).name}',
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      void check(Brightness current) {
        expect(find.text('Theme: ${current.name}'), findsOneWidget);
        expect(find.text('Child: ${current.name}'), findsOneWidget);
        final target = current == Brightness.light ? 'dark' : 'light';
        expect(find.byTooltip('Switch to $target mode'), findsOneWidget);
      }

      Future<void> toggle() async {
        await tester.tap(find.byType(BrightnessToggleButton));
        await tester.pumpAndSettle();
      }

      await configure(null, Brightness.light);
      final child = tester.element(find.byKey(key));
      check(Brightness.light);
      await toggle();
      check(Brightness.dark);
      await configure(Brightness.light, Brightness.light);
      check(Brightness.dark);
      await toggle();
      check(Brightness.light);
      await configure(Brightness.dark, Brightness.light);
      check(Brightness.dark);
      await configure(null, Brightness.light);
      check(Brightness.light);
      await configure(Brightness.dark, Brightness.light);
      check(Brightness.dark);
      await toggle();
      check(Brightness.light);
      await configure(null, Brightness.dark);
      check(Brightness.light);
      await configure(null, Brightness.light);
      check(Brightness.light);
      expect(tester.element(find.byKey(key)), same(child));
    },
  );
}
