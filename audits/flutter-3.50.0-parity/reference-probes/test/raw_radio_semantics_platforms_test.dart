import 'dart:ui' show SemanticsFlag;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Registry extends RadioGroupRegistry<int> {
  _Registry(this.groupValue);

  @override
  final int? groupValue;

  @override
  ValueChanged<int?> get onChanged => (_) {};

  @override
  void registerClient(RadioClient<int> radio) {}

  @override
  void unregisterClient(RadioClient<int> radio) {}
}

class _FrenchWidgets extends DefaultWidgetsLocalizations {
  @override
  String get radioButtonUnselectedLabel => 'Non sélectionné';
}

class _FrenchDelegate extends LocalizationsDelegate<WidgetsLocalizations> {
  const _FrenchDelegate();

  @override
  bool isSupported(Locale locale) => locale.languageCode == 'fr';

  @override
  Future<WidgetsLocalizations> load(Locale locale) =>
      SynchronousFuture<WidgetsLocalizations>(_FrenchWidgets());

  @override
  bool shouldReload(_FrenchDelegate old) => false;
}

void main() {
  testWidgets(
    'RawRadio reports explicit selection only for VoiceOver platforms',
    (tester) async {
      final handle = tester.ensureSemantics();
      final node = FocusNode();
      addTearDown(node.dispose);

      try {
        final apple =
            defaultTargetPlatform == TargetPlatform.iOS ||
            defaultTargetPlatform == TargetPlatform.macOS;
        for (final selected in [false, true]) {
          await tester.pumpWidget(
            WidgetsApp(
              color: const Color(0xFF000000),
              builder: (context, child) => Center(
                child: RawRadio<int>(
                  value: 1,
                  mouseCursor: const WidgetStatePropertyAll(
                    SystemMouseCursors.click,
                  ),
                  toggleable: false,
                  focusNode: node,
                  autofocus: false,
                  enabled: true,
                  groupRegistry: _Registry(selected ? 1 : 2),
                  builder: (context, state) =>
                      const SizedBox.square(dimension: 24),
                ),
              ),
            ),
          );
          final semantics = tester.getSemantics(find.byType(RawRadio<int>));
          expect(semantics.hasFlag(SemanticsFlag.hasSelectedState), apple);
          expect(
            semantics.hasFlag(SemanticsFlag.isSelected),
            apple && selected,
          );
          expect(semantics.hasFlag(SemanticsFlag.isChecked), selected);
          expect(semantics.hint, apple && !selected ? 'Not selected' : isEmpty);
        }
      } finally {
        handle.dispose();
      }
    },
    variant: TargetPlatformVariant.all(),
  );

  testWidgets('RawRadio uses the nearest widget localization for its hint', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final node = FocusNode();
    addTearDown(node.dispose);
    try {
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xFF000000),
          supportedLocales: const [Locale('fr')],
          locale: const Locale('fr'),
          localizationsDelegates: const [_FrenchDelegate()],
          builder: (context, child) => RawRadio<int>(
            value: 1,
            mouseCursor: const WidgetStatePropertyAll(SystemMouseCursors.click),
            toggleable: false,
            focusNode: node,
            autofocus: false,
            enabled: true,
            groupRegistry: _Registry(2),
            builder: (context, state) => const SizedBox.square(dimension: 24),
          ),
        ),
      );
      final semantics = tester.getSemantics(find.byType(RawRadio<int>));
      expect(semantics.hint, 'Non sélectionné');
    } finally {
      handle.dispose();
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
}
