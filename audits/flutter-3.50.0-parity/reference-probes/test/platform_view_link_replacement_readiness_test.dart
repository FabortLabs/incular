// Authored: pin what happens after a created link changes its view type.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Controller extends PlatformViewController {
  _Controller(this.viewId);

  @override
  final int viewId;

  @override
  Future<void> clearFocus() async {}

  @override
  Future<void> dispatchPointerEvent(PointerEvent event) async {}

  @override
  Future<void> dispose() async {}
}

void main() {
  testWidgets('replacement uses the original link readiness flag', (
    tester,
  ) async {
    final params = <PlatformViewCreationParams>[];
    final surfaceIds = <int>[];

    Widget link(String type) {
      return SizedBox(
        width: 200,
        height: 100,
        child: PlatformViewLink(
          viewType: type,
          onCreatePlatformView: (creation) {
            params.add(creation);
            return _Controller(creation.id);
          },
          surfaceFactory: (context, controller) {
            surfaceIds.add(controller.viewId);
            return const SizedBox.expand();
          },
        ),
      );
    }

    await tester.pumpWidget(link('webview'));
    expect(surfaceIds, isEmpty);
    params.single.onPlatformViewCreated(params.single.id);
    await tester.pump();
    expect(surfaceIds, [params.first.id]);

    await tester.pumpWidget(link('maps'));
    expect(params, hasLength(2));
    expect(surfaceIds, [params.first.id, params.last.id]);
    params.last.onPlatformViewCreated(params.last.id);
    await tester.pump();
    expect(surfaceIds, [params.first.id, params.last.id]);
  });
}
