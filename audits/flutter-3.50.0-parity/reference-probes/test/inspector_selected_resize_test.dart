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
  testWidgets('One selected inspector ID reports the new layout offset', (
    tester,
  ) async {
    addTearDown(inspector.selection.clear);
    addTearDown(tester.view.reset);

    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(200, 120);
    const box = ValueKey('watched-cell');
    await tester.pumpWidget(
      const Center(child: SizedBox(key: box, width: 20, height: 20)),
    );
    final element = tester.element(find.byKey(box));
    final render = element.renderObject;
    expect(inspector.setSelection(element), isTrue);
    const group = 'resize';
    final id = inspector.toId(element, group)!;
    addTearDown(() => inspector.disposeGroup(group));

    Future<void> check(String x, String y) async {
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
    }

    await check('90.0', '50.0');
    tester.view.physicalSize = const Size(280, 140);
    await tester.pump();
    expect(tester.element(find.byKey(box)), same(element));
    expect(inspector.selection.currentElement, same(element));
    expect(inspector.selection.current, same(render));
    await check('130.0', '60.0');
  });
}
