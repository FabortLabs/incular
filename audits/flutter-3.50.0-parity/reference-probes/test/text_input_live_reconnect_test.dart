import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client with TextInputClient {
  @override
  TextEditingValue? currentTextEditingValue;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  testWidgets('reconnect reads live state and replays initial configuration', (
    tester,
  ) async {
    const channel = SystemChannels.textInput;
    final messenger = tester.binding.defaultBinaryMessenger;
    final outgoing = <MethodCall>[];
    messenger.setMockMethodCallHandler(channel, (call) async {
      outgoing.add(call);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final client = _Client();
    const initial = TextInputConfiguration(inputType: TextInputType.multiline);
    const updated = TextInputConfiguration();
    final connection = TextInput.attach(client, initial);
    final attach = outgoing.single;
    expect(attach.method, 'TextInput.setClient');
    expect((attach.arguments as List<Object?>)[1], initial.toJson());
    connection.updateConfig(updated);
    connection.setEditingState(const TextEditingValue(text: 'old'));
    outgoing.clear();

    Future<void> reconnect(Object? arguments) async {
      await messenger.handlePlatformMessage(
        channel.name,
        const JSONMethodCodec().encodeMethodCall(
          MethodCall('TextInputClient.requestExistingInputState', arguments),
        ),
        null,
      );
    }

    client.currentTextEditingValue = const TextEditingValue(text: 'latest');
    await reconnect(<String>['not a client ID']);
    expect(outgoing.map((call) => call.method), <String>[
      'TextInput.setClient',
      'TextInput.setEditingState',
    ]);
    expect(outgoing.first.arguments, attach.arguments);
    expect(outgoing.last.arguments, client.currentTextEditingValue!.toJSON());

    outgoing.clear();
    client.currentTextEditingValue = null;
    await reconnect(null);
    expect(outgoing.single.method, 'TextInput.setClient');
    expect(outgoing.single.arguments, attach.arguments);

    outgoing.clear();
    connection.connectionClosedReceived();
    await reconnect(null);
    expect(outgoing, isEmpty);
  });
}
