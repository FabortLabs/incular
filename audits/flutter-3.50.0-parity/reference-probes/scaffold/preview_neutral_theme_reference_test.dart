import 'package:flutter/widget_previews.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:widget_preview_scaffold/src/widget_preview.dart';
import 'package:widget_preview_scaffold/src/widget_preview_rendering.dart';

import 'utils/widget_preview_scaffold_test_utils.dart';

final class _Accent extends InheritedWidget {
  const _Accent(this.value, {required super.child});

  final String value;

  static String read(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Accent>()!.value;

  @override
  bool updateShouldNotify(_Accent oldWidget) => value != oldWidget.value;
}

final class _Density extends InheritedWidget {
  const _Density(this.value, {required super.child});

  final String value;

  static String read(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Density>()!.value;

  @override
  bool updateShouldNotify(_Density oldWidget) => value != oldWidget.value;
}

Widget _label(BuildContext context, String name) => Text(
  '$name: ${_Accent.read(context)}, ${_Density.read(context)}, '
  '${MediaQuery.platformBrightnessOf(context).name}',
);

final class _OuterTheme extends PreviewThemeData {
  const _OuterTheme();

  @override
  Widget apply(BuildContext context, Widget child) {
    expect(_Accent.read(context), 'ambient');
    expect(_Density.read(context), 'normal');
    final dark = MediaQuery.platformBrightnessOf(context) == Brightness.dark;
    return _Accent(
      dark ? 'gold' : 'blue',
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Builder(builder: (context) => _label(context, 'Outer witness')),
          child,
        ],
      ),
    );
  }
}

final class _InnerTheme extends PreviewThemeData {
  const _InnerTheme();

  @override
  Widget apply(BuildContext context, Widget child) {
    expect(_Accent.read(context), 'ambient');
    final dark = MediaQuery.platformBrightnessOf(context) == Brightness.dark;
    return _Density(dark ? 'roomy' : 'compact', child: child);
  }
}

void main() {
  testWidgets('neutral preview theme composition and no-theme fallback', (
    tester,
  ) async {
    final controller = FakeWidgetPreviewScaffoldController();
    Future<void> check(Brightness brightness, List<String> expected) async {
      await tester.pumpWidget(
        WidgetPreviewerWidgetScaffolding(
          child: _Accent(
            'ambient',
            child: _Density(
              'normal',
              child: Column(
                children: [
                  for (final name in ['Themed', 'Plain'])
                    Expanded(
                      child: WidgetPreviewWidget(
                        key: ValueKey(name),
                        controller: controller,
                        preview: WidgetPreview.test(
                          previewData: Preview(
                            brightness: brightness,
                            theme: name == 'Themed'
                                ? () => const MultiPreviewThemeData([
                                    _OuterTheme(),
                                    _InnerTheme(),
                                  ])
                                : null,
                          ),
                          builder: () => Builder(
                            builder: (context) => _label(context, name),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      for (final label in expected) {
        expect(find.text(label), findsOneWidget);
      }
    }

    await check(Brightness.light, [
      'Outer witness: blue, normal, light',
      'Themed: blue, compact, light',
      'Plain: ambient, normal, light',
    ]);
    await check(Brightness.dark, [
      'Outer witness: gold, normal, dark',
      'Themed: gold, roomy, dark',
      'Plain: ambient, normal, dark',
    ]);
  });
}
