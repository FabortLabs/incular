import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Inspector with WidgetInspectorService {
  final extensions = <String, ServiceExtensionCallback>{};

  @override
  void registerServiceExtension({
    required String name,
    required ServiceExtensionCallback callback,
    required RegisterServiceExtensionCallback registerExtension,
  }) {
    extensions[name] = callback;
  }
}

void main() {
  final inspector = _Inspector();
  final previousInspector = WidgetInspectorService.instance;
  final previousPresentError = FlutterError.presentError;
  WidgetInspectorService.instance = inspector;
  tearDownAll(() {
    WidgetInspectorService.instance = previousInspector;
    FlutterError.presentError = previousPresentError;
  });
  for (final alignment in [Alignment.center, Alignment.topLeft]) {
    testWidgets('The selected $alignment box reports the new layout', (
      tester,
    ) async {
      addTearDown(inspector.selection.clear);
      addTearDown(tester.view.reset);

      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(200, 120);
      const box = ValueKey('watched-cell');
      await tester.pumpWidget(
        Align(
          alignment: alignment,
          child: const SizedBox(key: box, width: 20, height: 20),
        ),
      );
      final element = tester.element(find.byKey(box));
      final render = element.renderObject;
      expect(inspector.setSelection(element), isTrue);
      const group = 'resize';
      final id = inspector.toId(element, group)!;
      addTearDown(() => inspector.disposeGroup(group));

      Future<void> check(
        String x,
        String y,
        String maxWidth,
        String maxHeight,
      ) async {
        final response = await inspector.extensions['getLayoutExplorerNode']!({
          'id': id,
          'groupName': group,
          'subtreeDepth': '1',
        });
        final details = response['result']! as Map<String, Object?>;
        final size = details['size']! as Map<String, Object?>;
        final placement = details['parentData']! as Map<String, Object?>;
        expect((size['width'], size['height']), ('20.0', '20.0'));
        expect((placement['offsetX'], placement['offsetY']), (x, y));
        final constraints = details['constraints']! as Map<String, Object?>;
        expect(
          (constraints['maxWidth'], constraints['maxHeight']),
          (maxWidth, maxHeight),
        );
      }

      final centered = alignment == Alignment.center;
      await check(
        centered ? '90.0' : '0.0',
        centered ? '50.0' : '0.0',
        '200.0',
        '120.0',
      );
      tester.view.physicalSize = const Size(280, 140);
      await tester.pump();
      expect(tester.element(find.byKey(box)), same(element));
      expect(inspector.selection.currentElement, same(element));
      expect(inspector.selection.current, same(render));
      await check(
        centered ? '130.0' : '0.0',
        centered ? '60.0' : '0.0',
        '280.0',
        '140.0',
      );
    });
  }
}
