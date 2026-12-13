import 'package:flutter/widget_previews.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:widget_preview_scaffold/src/controls.dart';
import 'package:widget_preview_scaffold/src/widget_preview.dart';
import 'package:widget_preview_scaffold/src/widget_preview_rendering.dart';

import 'utils/widget_preview_scaffold_test_utils.dart';

final class _ThemedPreview extends PreviewThemeData {
  const _ThemedPreview();

  @override
  Widget apply(BuildContext context, Widget child) {
    return StatefulBuilder(
      key: const ValueKey('restart.theme'),
      builder: (context, _) => Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            MediaQuery.platformBrightnessOf(context) == Brightness.dark
                ? 'Dark theme'
                : 'Light theme',
          ),
          child,
        ],
      ),
    );
  }
}

void main() {
  testWidgets('a local restart remounts the theme and child, not brightness', (
    tester,
  ) async {
    final controller = FakeWidgetPreviewScaffoldController();
    const cardKey = ValueKey('restart.card');
    const neighborKey = ValueKey('restart.neighbor');
    final card = WidgetPreviewWidget(
      key: cardKey,
      controller: controller,
      preview: WidgetPreview.test(
        previewData: Preview(theme: () => const _ThemedPreview()),
        builder: () => StatefulBuilder(
          key: const ValueKey('restart.leaf'),
          builder: (_, _) => const Text('Preview leaf'),
        ),
      ),
    );
    await tester.pumpWidget(
      WidgetPreviewerWidgetScaffolding(
        child: Column(
          children: [
            Expanded(child: card),
            const Text('Neighbor', key: neighborKey),
          ],
        ),
      ),
    );

    State state(String key) => tester.state(find.byKey(ValueKey(key)));
    final theme = state('restart.theme');
    final leaf = state('restart.leaf');
    final neighbor = tester.element(find.byKey(neighborKey));
    final cardState = tester.state<WidgetPreviewWidgetState>(
      find.byKey(cardKey),
    );
    await tester.tap(find.byType(BrightnessToggleButton));
    await tester.pumpAndSettle();
    expect(cardState.brightnessListenable.value, Brightness.dark);
    expect(find.text('Dark theme'), findsOneWidget);
    expect(state('restart.theme'), same(theme));
    expect(state('restart.leaf'), same(leaf));
    final originalSize = cardState.lastChildSize;

    final placeholder = find.byWidgetPredicate((widget) {
      return widget is SizedBox &&
          widget.width == originalSize.width &&
          widget.height == originalSize.height;
    });
    await tester.tap(find.byType(SoftRestartButton));
    await tester.pump();
    expect(placeholder, findsOneWidget);
    expect(find.text('Dark theme'), findsNothing);
    expect(theme.mounted, isFalse);
    expect(leaf.mounted, isFalse);
    expect(cardState.brightnessListenable.value, Brightness.dark);
    expect(tester.element(find.byKey(neighborKey)), same(neighbor));

    await tester.pump();
    expect(placeholder, findsNothing);
    expect(state('restart.theme'), isNot(same(theme)));
    expect(state('restart.leaf'), isNot(same(leaf)));
    expect(find.text('Dark theme'), findsOneWidget);
    expect(cardState.brightnessListenable.value, Brightness.dark);
    expect(tester.element(find.byKey(neighborKey)), same(neighbor));
  });
}
