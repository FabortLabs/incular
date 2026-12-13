import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('HTML creation does not wait for nonempty layout', (
    WidgetTester tester,
  ) async {
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    final requests = <MethodCall>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
      MethodCall request,
    ) async {
      requests.add(request);
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(
        SystemChannels.platform_views,
        null,
      ),
    );

    final key = GlobalKey();
    final created = <int>[];
    Widget view(double size) => Center(
      child: SizedBox.square(
        dimension: size,
        child: HtmlElementView(
          key: key,
          viewType: 'zero-layout-fixture',
          onPlatformViewCreated: created.add,
        ),
      ),
    );

    await tester.pumpWidget(view(0));
    await tester.pumpAndSettle();
    expect(requests.map((request) => request.method), ['create']);
    expect(created, hasLength(1));
    final id = created.single;
    final args = requests.single.arguments as Map<Object?, Object?>;
    expect(args['id'], id);
    expect(args['viewType'], 'zero-layout-fixture');
    await tester.pumpWidget(view(100));
    await tester.pumpAndSettle();
    expect(created, [id]);
    expect(requests.map((request) => request.method), ['create']);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(requests.map((request) => request.method), ['create', 'dispose']);
    expect(requests.last.arguments, id);
  });
}
