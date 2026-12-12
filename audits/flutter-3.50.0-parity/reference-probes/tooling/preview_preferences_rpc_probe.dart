import 'dart:convert';
import 'dart:io';

import 'package:dtd/dtd.dart';
import 'package:file/memory.dart';
import 'package:flutter_tools/src/base/logger.dart';
import 'package:flutter_tools/src/base/process.dart';
import 'package:flutter_tools/src/project.dart';
import 'package:flutter_tools/src/widget_preview/analytics.dart';
import 'package:flutter_tools/src/widget_preview/dtd_services.dart';
import 'package:json_rpc_2/json_rpc_2.dart';
import 'package:test/fake.dart';

class _UnusedLauncher extends Fake implements DtdLauncher {
  @override
  Future<void> dispose() async {}
}

class _Analytics extends Fake implements WidgetPreviewAnalytics {}

void check(bool condition, String description) {
  if (!condition) throw StateError(description);
}

Future<void> main() async {
  final daemon = await Process.start(Platform.resolvedExecutable, [
    'tooling-daemon',
    '--machine',
  ]);
  final errors = daemon.stderr.drain<void>();
  final hooks = ShutdownHooks();
  final logger = BufferLogger.test();
  DartToolingDaemon? client;
  try {
    final first = await daemon.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .first
        .timeout(const Duration(seconds: 10));
    final uri = Uri.parse(
      jsonDecode(first)['tooling_daemon_details']['uri'] as String,
    );
    final fs = MemoryFileSystem.test();
    final host = WidgetPreviewDtdServices(
      addUuidToServiceName: true,
      dtdLauncher: _UnusedLauncher(),
      fs: fs,
      logger: logger,
      onHotRestartPreviewerRequest: () {},
      previewAnalytics: _Analytics(),
      project: FlutterProject.fromDirectoryTest(fs.directory('project')),
      shutdownHooks: hooks,
    );
    await host.connect(dtdWsUri: uri);
    client = await DartToolingDaemon.connect(uri);
    final connection = client;
    Future<DTDResponse> get(String key) => connection.call(
      host.widgetPreviewService,
      'getPreference',
      params: {'key': key},
    );
    Future<DTDResponse> set(String key, Object? value) => connection.call(
      host.widgetPreviewService,
      'setPreference',
      params: {'key': key, 'value': value},
    );
    Future<void> checkMissing(String key) async {
      try {
        await get(key);
      } on RpcException catch (error) {
        check(error.code == 200, 'missing key has status code 200');
        check(
          error.message == 'No entry for $key in preferences.',
          'missing key identifies entry',
        );
        return;
      }
      throw StateError('missing key unexpectedly succeeded');
    }

    final file = host.preferences.file;
    check(
      file.existsSync() && file.readAsStringSync().isEmpty,
      'new preferences file is empty',
    );
    await checkMissing('myKey');
    check(
      (await set('myKey', 'foo')).type == 'Success',
      'write acknowledges success',
    );
    final initial = await get('myKey');
    check(
      initial.type == 'StringResponse' && initial.result['value'] == 'foo',
      'typed string response',
    );
    await set('myKey', 'bar');
    check(
      (await get('myKey')).result['value'] == 'bar',
      'replacement visible immediately',
    );
    await set('flag', true);
    final flag = await get('flag');
    check(
      flag.type == 'BoolResponse' && flag.result['value'] == true,
      'typed boolean response',
    );
    await set('myKey', null);
    await checkMissing('myKey');
    final disk = jsonDecode(file.readAsStringSync()) as Map;
    check(
      disk.length == 1 && disk['flag'] == true,
      'removal preserves persisted sibling',
    );
    Future<RpcException> expectError(Future<DTDResponse> invocation) async {
      try {
        await invocation;
      } on RpcException catch (error) {
        return error;
      }
      throw StateError('invalid request unexpectedly succeeded');
    }

    final badKey = await expectError(
      connection.call(
        host.widgetPreviewService,
        'getPreference',
        params: {'key': 3},
      ),
    );
    check(badKey.code == -32602, 'non-string key is invalid params');
    final missingValue = await expectError(
      connection.call(
        host.widgetPreviewService,
        'setPreference',
        params: {'key': 'flag'},
      ),
    );
    check(
      missingValue.code == -32602,
      'absent value is invalid params, distinct from null',
    );
    await set('number', 12);
    check(
      jsonDecode(file.readAsStringSync())['number'] == 12,
      'unsupported values still persist',
    );
    final unsupported = await expectError(get('number'));
    check(
      unsupported.code == -32000,
      'unsupported response value: ${unsupported.code} ${unsupported.message}',
    );
    print(
      'Pinned widget preview host preference calls passed over the real Dart Tooling Daemon.',
    );
  } finally {
    try {
      await client?.close();
      await hooks.runShutdownHooks(logger);
    } finally {
      daemon.kill();
      await daemon.exitCode;
      await errors;
    }
  }
}
