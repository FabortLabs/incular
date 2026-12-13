import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _EnglishOnly extends LocalizationsDelegate<Object> {
  const _EnglishOnly();

  @override
  bool isSupported(Locale locale) => locale.languageCode == 'en';

  @override
  Future<Object> load(Locale locale) =>
      SynchronousFuture<Object>(const Object());

  @override
  bool shouldReload(_EnglishOnly old) => false;
}

void main() {
  testWidgets(
    'A callback locale can lack an application resource without stopping the app',
    (tester) async {
      final platform = tester.binding.platformDispatcher;
      platform.localesTestValue = const [
        Locale('en', 'US'),
        Locale('zh', 'CN'),
      ];
      addTearDown(platform.clearLocalesTestValue);
      List<Locale>? preferred;
      Iterable<Locale>? supported;
      Locale? mounted;
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xFF000000),
          localizationsDelegates: const [_EnglishOnly()],
          localeListResolutionCallback: (locales, validLocales) {
            preferred = locales;
            supported = validLocales;
            return const Locale('fr', 'FR');
          },
          localeResolutionCallback: (_, _) =>
              throw StateError('list callback took precedence'),
          builder: (context, child) {
            mounted = Localizations.localeOf(context);
            return const SizedBox.shrink();
          },
        ),
      );
      expect(preferred, const [Locale('en', 'US'), Locale('zh', 'CN')]);
      expect(supported, const [Locale('en', 'US')]);
      expect(mounted, const Locale('fr', 'FR'));
      expect(
        tester.takeException(),
        "Warning: This application's locale, fr_FR, is not supported by all of its localization delegates.",
      );
    },
  );
}
