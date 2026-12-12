import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _FrenchWidgets extends DefaultWidgetsLocalizations {
  @override
  String get copyButtonLabel => 'Copier';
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
    'Widget resource lookup distinguishes outside, app default, and explicit override',
    (tester) async {
      await tester.pumpWidget(
        Builder(
          builder: (context) {
            expect(
              () => debugCheckHasWidgetsLocalizations(context),
              throwsA(
                isA<FlutterError>().having(
                  (error) => error.message,
                  'message',
                  contains('No WidgetsLocalizations found.'),
                ),
              ),
            );
            return WidgetsApp(
              color: const Color(0xFF000000),
              builder: (context, _) {
                expect(debugCheckHasWidgetsLocalizations(context), isTrue);
                final defaults = WidgetsLocalizations.of(context);
                expect(defaults.copyButtonLabel, 'Copy');
                expect(defaults.reorderItemToStart, 'Move to the start');
                expect(defaults.radioButtonUnselectedLabel, 'Not selected');
                expect(defaults.textDirection, TextDirection.ltr);
                return Localizations.override(
                  context: context,
                  locale: const Locale('fr'),
                  delegates: const [_FrenchDelegate()],
                  child: Builder(
                    builder: (context) {
                      final override = WidgetsLocalizations.of(context);
                      expect(override.copyButtonLabel, 'Copier');
                      expect(override.reorderItemUp, 'Move up');
                      expect(override.cutButtonLabel, 'Cut');
                      return const SizedBox();
                    },
                  ),
                );
              },
            );
          },
        ),
      );
    },
  );
}
