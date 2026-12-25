import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/desktop/widgets/terminal_context_menu.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/terminal_model.dart';
import 'package:flutter_hbb/models/terminal_mouse_handler.dart';
import 'package:flutter_hbb/models/terminal_tool_actions.dart';
import 'package:flutter_test/flutter_test.dart';

const _terminalSize = Size(400, 120);

class _FakeFFI implements FFI {
  @override
  String id = 'test-peer';

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _RecordingTerminalModel extends TerminalModel {
  final pasted = <String>[];
  final sent = <String>[];

  _RecordingTerminalModel() : super(_FakeFFI());

  @override
  Future<void> pasteText(String data) async {
    pasted.add(data);
  }

  @override
  Future<void> sendVirtualKey(String data) async {
    sent.add(data);
  }
}

class _ClipboardStub {
  final written = <String>[];
  String? readText;

  Future<Object?> handle(MethodCall call) async {
    switch (call.method) {
      case 'Clipboard.setData':
        written.add((call.arguments as Map)['text'] as String);
        return null;
      case 'Clipboard.getData':
        return readText == null ? null : {'text': readText};
    }
    return null;
  }
}

/// Stands in for the desktop terminal page: it renders and persists the size
/// through the same [TerminalFontSize] owner the page uses, and opens the menu
/// from a plain button so the test does not depend on which widget wins the
/// terminal tap arena.
class _MenuHarness extends StatefulWidget {
  const _MenuHarness({required this.model, required this.onFontSize});

  final TerminalModel model;
  final ValueChanged<double> onFontSize;

  @override
  State<_MenuHarness> createState() => _MenuHarnessState();
}

class _MenuHarnessState extends State<_MenuHarness> {
  late final TerminalFontSize _fontSize = TerminalFontSize(
    baseSize: 13,
    persistedValue: '13',
    onChanged: (size) {
      setState(() {});
      widget.onFontSize(size);
    },
  );

  void _open(BuildContext context) {
    showTerminalContextMenu(
      context: context,
      position: const Offset(40, 30),
      model: widget.model,
      fontSize: _fontSize,
      // Translation lookups need the native bridge, which tests lack.
      label: (text) => text,
    );
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      home: Scaffold(
        body: Column(
          children: [
            SizedBox(
              width: _terminalSize.width,
              height: _terminalSize.height,
              child: TerminalMouseInteraction(
                widget.model.terminal,
                controller: widget.model.terminalController,
                textStyle: _fontSize.style,
              ),
            ),
            Builder(
              builder: (context) => TextButton(
                onPressed: () => _open(context),
                child: const Text('open-menu'),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

void main() {
  late _RecordingTerminalModel model;
  late _ClipboardStub clipboard;
  late List<double> reportedFontSizes;

  setUp(() {
    model = _RecordingTerminalModel();
    clipboard = _ClipboardStub();
    reportedFontSizes = <double>[];
  });

  tearDown(() => model.dispose());

  Future<void> pumpHarness(WidgetTester tester) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      clipboard.handle,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger
          .setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await tester.pumpWidget(
      _MenuHarness(model: model, onFontSize: reportedFontSizes.add),
    );
  }

  Future<void> openMenu(WidgetTester tester) async {
    await tester.tap(find.text('open-menu'));
    await tester.pumpAndSettle();
  }

  Future<void> tapItem(WidgetTester tester, String label) async {
    await openMenu(tester);
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  // MenuEntryButton paints disabled entries with the grey style, which is the
  // only unambiguous way to read the entry state from the label text.
  bool entryDisabled(WidgetTester tester, String label) =>
      tester.widget<Text>(find.text(label)).style?.color == Colors.grey;

  testWidgets('the menu offers copy, paste and productivity entries',
      (tester) async {
    await pumpHarness(tester);
    await openMenu(tester);

    expect(find.text('Copy to clipboard'), findsOneWidget);
    expect(find.text('Paste'), findsOneWidget);
    expect(find.text('Select All'), findsOneWidget);
    expect(find.text('Clear'), findsOneWidget);
    expect(find.text('Increase font size'), findsOneWidget);
    expect(find.text('Decrease font size'), findsOneWidget);
    expect(find.text('Reset font size'), findsOneWidget);
  });

  testWidgets('Copy is disabled and inert without a selection', (tester) async {
    await pumpHarness(tester);
    await openMenu(tester);

    expect(entryDisabled(tester, 'Copy to clipboard'), isTrue);
    await tester.tap(find.text('Copy to clipboard'));
    await tester.pumpAndSettle();

    expect(clipboard.written, isEmpty);
  });

  testWidgets('Copy writes the selected buffer text', (tester) async {
    model.terminal.write('hello world\r\n');
    model.terminalController.setSelection(
      model.terminal.buffer.createAnchor(0, 0),
      model.terminal.buffer.createAnchor(model.terminal.viewWidth, 0),
    );
    await pumpHarness(tester);
    await openMenu(tester);

    expect(entryDisabled(tester, 'Copy to clipboard'), isFalse);
    await tester.tap(find.text('Copy to clipboard'));
    await tester.pumpAndSettle();

    expect(clipboard.written, ['hello world']);
  });

  testWidgets('Paste routes the clipboard through TerminalModel.pasteText',
      (tester) async {
    clipboard.readText = 'pasted text';
    await pumpHarness(tester);
    await tapItem(tester, 'Paste');

    expect(model.pasted, ['pasted text']);
  });

  testWidgets('Select All selects the whole buffer', (tester) async {
    model.terminal.write('first\r\nsecond\r\n');
    await pumpHarness(tester);

    expect(model.terminalController.selection, isNull);
    await tapItem(tester, 'Select All');

    final selection = model.terminalController.selection!;
    expect(selection.isCollapsed, isFalse);
    expect(model.terminal.buffer.getText(selection), contains('second'));
  });

  testWidgets('Clear empties the local view and types nothing into the peer',
      (tester) async {
    model.terminal.write('first\r\nsecond\r\n');
    await pumpHarness(tester);
    await tapItem(tester, 'Clear');

    expect(model.sent, isEmpty);
    expect(model.terminal.buffer.height, model.terminal.viewHeight);

    await tapItem(tester, 'Select All');
    expect(
      model.terminal.buffer.getText(model.terminalController.selection!).trim(),
      isEmpty,
    );
  });

  testWidgets('font size entries step the size the page renders',
      (tester) async {
    await pumpHarness(tester);
    await tapItem(tester, 'Increase font size');
    await tapItem(tester, 'Increase font size');
    await tapItem(tester, 'Decrease font size');
    await tapItem(tester, 'Reset font size');

    expect(reportedFontSizes, [15.0, 17.0, 15.0, 13.0]);
  });
}
