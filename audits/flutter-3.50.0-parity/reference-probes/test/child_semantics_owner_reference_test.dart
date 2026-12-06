import 'dart:ui' show SemanticsUpdate;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class _Manifold extends ChangeNotifier implements PipelineManifold {
  @override
  bool get semanticsEnabled => true;

  @override
  void requestVisualUpdate() {}
}

class _SemanticBox extends RenderConstrainedBox {
  _SemanticBox(this.semanticLabel)
    : super(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 40,
          height: 20,
        ),
      );

  String semanticLabel;
  VoidCallback? onDescribe;

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    config
      ..isSemanticBoundary = true
      ..textDirection = TextDirection.ltr
      ..label = semanticLabel;
    onDescribe?.call();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'A child semantics publication cannot directly dirty its parent owner',
    () {
      final manifold = _Manifold();
      final rootBox = _SemanticBox('parent');
      final childBox = _SemanticBox('child');
      var parentDescriptions = 0;
      rootBox.onDescribe = () => parentDescriptions++;
      var childPublications = 0;
      Object? parentMutationError;
      final parent = PipelineOwner(
        onSemanticsOwnerCreated: rootBox.scheduleInitialSemantics,
        onSemanticsUpdate: (SemanticsUpdate update) => update.dispose(),
      )..rootNode = rootBox;
      final child = PipelineOwner(
        onSemanticsOwnerCreated: childBox.scheduleInitialSemantics,
        onSemanticsUpdate: (SemanticsUpdate update) {
          childPublications++;
          try {
            rootBox.markNeedsSemanticsUpdate();
          } catch (error) {
            parentMutationError = error;
          } finally {
            update.dispose();
          }
        },
      )..rootNode = childBox;
      parent
        ..adoptChild(child)
        ..attach(manifold);
      rootBox.layout(const BoxConstraints());
      childBox.layout(const BoxConstraints());
      rootBox.markNeedsSemanticsUpdate();
      childBox.markNeedsSemanticsUpdate();
      final beforeFlush = parentDescriptions;
      expect(childPublications, 0);
      parent.flushSemantics();
      expect(childPublications, 1);
      expect(parentMutationError, isAssertionError);
      expect(parentDescriptions, beforeFlush);

      // A legal update after the flush still reaches the same parent.
      rootBox.semanticLabel = 'parent updated';
      rootBox.markNeedsSemanticsUpdate();
      parent.flushSemantics();
      expect(parent.semanticsOwner!.rootSemanticsNode!.label, 'parent updated');
      parent.detach();
      manifold.dispose();
    },
  );
}
