import 'dart:convert';

import 'package:file/memory.dart';
import 'package:flutter_tools/src/widget_preview/persistent_preferences.dart';

void check(bool condition, String reason) {
  if (!condition) throw StateError(reason);
}

void main() {
  final fs = MemoryFileSystem.test();
  final store = PersistentPreferences(fs: fs);
  check(store.file.existsSync(), 'the file must exist immediately');
  check(store.file.readAsStringSync().isEmpty, 'the new file must be empty');
  check(store['myKey'] == null, 'missing key must be null');
  store['myKey'] = 'foo';
  check(store['myKey'] == 'foo', 'first value must round trip');
  check(jsonDecode(store.file.readAsStringSync())['myKey'] == 'foo', 'write first value');
  store['myKey'] = 'bar';
  check(jsonDecode(store.file.readAsStringSync())['myKey'] == 'bar', 'replace first value');
  store['flag'] = true;
  check(store['flag'] == true, 'boolean value');
  store['myKey'] = null;
  final values = jsonDecode(store.file.readAsStringSync()) as Map;
  check(!values.containsKey('myKey') && values['flag'] == true, 'remove only the named entry');
  check(PersistentPreferences(fs: fs)['flag'] == true, 'the next instance reads saved values');
  store.file.writeAsStringSync('{invalid}');
  store.syncSettings();
  check(store['flag'] == null, 'malformed JSON safely clears this snapshot');
  print('Pinned PersistentPreferences storage checks passed.');
}
