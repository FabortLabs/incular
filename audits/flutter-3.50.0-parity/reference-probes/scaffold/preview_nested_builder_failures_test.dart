import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widget_previews.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:widget_preview_scaffold/src/widget_preview.dart';
import 'package:widget_preview_scaffold/src/widget_preview_rendering.dart';
import 'package:widget_preview_scaffold/src/widget_preview_scaffold_controller.dart';

import 'utils/widget_preview_scaffold_test_utils.dart';

Future<WidgetPreviewScaffoldController> makeController(
  Widget Function() broken,
) async {
  final controller = WidgetPreviewScaffoldController(
    dtdServicesOverride: FakeWidgetPreviewScaffoldDtdServices(),
    previews: () => [
      WidgetPreview.test(
        builder: broken,
        previewData: const Preview(name: 'Broken preview'),
      ),
      WidgetPreview.test(
        builder: () => const Text('Healthy neighbor'),
        previewData: const Preview(),
      ),
    ],
  );
  if (controller.filterBySelectedFileListenable.value) {
    await controller.toggleFilterBySelectedFile();
  }
  await controller.initialize();
  return controller;
}

void main() {
  testWidgets('An ordinary nested preview Builder uses ErrorWidget', (
    tester,
  ) async {
    final controller = await makeController(
      () => const SizedBox(width: 160, height: 60, child: _OrdinaryFailure()),
    );
    await tester.pumpWidget(TestWidgetPreviewScaffold(controller: controller));
    expect(tester.takeException(), isA<StateError>());
    await tester.pump();
    final fallback = find.byType(ErrorWidget);
    expect(fallback, findsOneWidget);
    expect(
      tester.widget<ErrorWidget>(fallback).message,
      contains('nested build failure'),
    );
    expect(find.byType(WidgetPreviewErrorWidget), findsNothing);
    expect(find.text('Healthy neighbor'), findsOneWidget);
  });

  testWidgets('A nested preview LayoutBuilder uses the layout error card', (
    tester,
  ) async {
    var fixed = false;
    final controller = await makeController(
      () => SizedBox(
        width: 160,
        height: 60,
        child: LayoutBuilder(
          builder: (_, _) {
            if (!fixed) {
              throw StateError('nested layout builder failure');
            }
            return const Text('Recovered layout builder');
          },
        ),
      ),
    );
    await tester.pumpWidget(TestWidgetPreviewScaffold(controller: controller));
    expect(
      tester.takeException(),
      isA<StateError>().having(
        (error) => error.message,
        'message',
        'nested layout builder failure',
      ),
    );
    await tester.pump();
    expect(find.byType(WidgetPreviewErrorWidget), findsOneWidget);
    expect(
      find.textContaining('nested layout builder failure'),
      findsOneWidget,
    );
    expect(find.text('Broken preview'), findsOneWidget);
    expect(find.text('Healthy neighbor'), findsOneWidget);

    fixed = true;
    unawaited(tester.binding.reassembleApplication());
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(find.byType(WidgetPreviewErrorWidget), findsNothing);
    expect(find.text('Recovered layout builder'), findsOneWidget);
  });
}

class _OrdinaryFailure extends StatelessWidget {
  const _OrdinaryFailure();

  @override
  Widget build(BuildContext context) =>
      Builder(builder: (_) => throw StateError('nested build failure'));
}
