import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:widget_preview_scaffold/src/controls.dart';
import 'package:widget_preview_scaffold/src/widget_preview_scaffold_controller.dart';

import 'utils/widget_preview_scaffold_test_utils.dart';

void main() {
  testWidgets('preview search fields menu keeps its last checked field', (
    tester,
  ) async {
    final controller = WidgetPreviewScaffoldController(
      previews: () => [],
      dtdServicesOverride: FakeWidgetPreviewScaffoldDtdServices(),
    );
    await controller.initialize();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: PreviewSearchControls(controller: controller)),
      ),
    );

    Future<void> select(String title) async {
      await tester.tap(find.byTooltip('Search fields'));
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      final item = find.ancestor(
        of: find.text(title),
        matching: find.byWidgetPredicate(
          (widget) => widget is CheckedPopupMenuItem,
        ),
      );
      expect(item, findsOneWidget);
      await tester.tap(item);
      await tester.pumpAndSettle();
      expect(find.text(title), findsNothing);
    }

    await tester.enterText(find.byType(TextField), 'awesome');
    await tester.pumpAndSettle();
    await select('Preview name');
    expect(controller.searchByPreviewNameListenable.value, isFalse);
    await select('Group name');
    expect(controller.searchByGroupNameListenable.value, isFalse);
    await select('Containing package');
    expect(controller.searchByContainingPackageListenable.value, isFalse);
    final warning = find.text('At least one search field must remain enabled.');
    expect(warning, findsNothing);
    await select('Containing script');
    expect(controller.searchByContainingScriptListenable.value, isTrue);
    expect(warning, findsOneWidget);
    await select('Preview name');
    expect(controller.searchByPreviewNameListenable.value, isTrue);
    expect(controller.searchQueryListenable.value, 'awesome');
  });
}
