import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class _CoordinateController extends Fake implements AndroidViewController {
  @override
  int get viewId => 0;

  @override
  bool get requiresViewComposition => false;

  @override
  bool get isCreated => true;

  @override
  bool get awaitingCreation => false;

  @override
  int get textureId => 0;

  @override
  late PointTransformer pointTransformer;

  @override
  Future<Size> setSize(Size size) async => size;

  @override
  Future<void> setOffset(Offset off) async {}

  @override
  void addOnPlatformViewCreatedListener(PlatformViewCreatedCallback listener) {}

  @override
  void removeOnPlatformViewCreatedListener(PlatformViewCreatedCallback listener) {}
}

void main() {
  testWidgets('AndroidViewSurface exposes its mounted local-coordinate conversion', (tester) async {
    final controller = _CoordinateController();
    await tester.pumpWidget(
      Align(
        alignment: Alignment.topLeft,
        child: Transform.translate(
          offset: const Offset(20, 30),
          child: Transform.scale(
            alignment: Alignment.topLeft,
            scale: 2,
            child: SizedBox(
              width: 100,
              height: 80,
              child: AndroidViewSurface(
                controller: controller,
                hitTestBehavior: PlatformViewHitTestBehavior.opaque,
                gestureRecognizers: const {},
              ),
            ),
          ),
        ),
      ),
    );
    expect(controller.pointTransformer(const Offset(80, 100)), const Offset(30, 35));
  });
}
