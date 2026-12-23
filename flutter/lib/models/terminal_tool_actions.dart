import 'package:flutter/services.dart';
import 'package:xterm/xterm.dart';

import 'terminal_copy_shortcut.dart';
import 'terminal_model.dart';

/// xterm 4.0.0 has no clear API, so clearing replays the escapes a local
/// terminal uses: erase scrollback, move home, erase the visible display.
const kTerminalClearSequence = '\x1b[3J\x1b[H\x1b[2J';

/// Matches the xterm `TerminalStyle` default so an unset option renders as
/// before.
const kTerminalFontSizeDefault = 13.0;
const kTerminalFontSizeMin = 8.0;
const kTerminalFontSizeMax = 32.0;
const kTerminalFontSizeStep = 2.0;

/// Shared productivity actions offered by the desktop context menu and the
/// mobile extra-keys tool row.
enum TerminalToolAction {
  copy,
  paste,
  selectAll,
  clear,
  zoomIn,
  zoomOut,
  zoomReset
}

const _terminalToolActions = {
  'Copy': TerminalToolAction.copy,
  'Paste': TerminalToolAction.paste,
  'Select All': TerminalToolAction.selectAll,
  'Clear': TerminalToolAction.clear,
  'A-': TerminalToolAction.zoomOut,
  'A+': TerminalToolAction.zoomIn,
  'Reset': TerminalToolAction.zoomReset,
};

/// Returns the tool action for an extra-keys label, or null when the label is
/// an ordinary key the terminal should receive as input.
TerminalToolAction? terminalToolActionFor(String label) =>
    _terminalToolActions[label];

double clampTerminalFontSize(double size) =>
    size.clamp(kTerminalFontSizeMin, kTerminalFontSizeMax).toDouble();

/// Reads the persisted terminal font size, falling back to the platform base
/// size when the option is unset or malformed.
double terminalFontSizeFromOption(String value, {required double fallback}) {
  final parsed = double.tryParse(value);
  if (parsed == null || !parsed.isFinite) return fallback;
  return clampTerminalFontSize(parsed);
}

double stepTerminalFontSize(double size, {required bool grow}) =>
    clampTerminalFontSize(
        grow ? size + kTerminalFontSizeStep : size - kTerminalFontSizeStep);

String terminalFontSizeOptionValue(double size) => size.round().toString();

Future<void> pasteTerminalClipboard(TerminalModel model) async {
  final data = await Clipboard.getData(Clipboard.kTextPlain);
  final text = data?.text;
  if (text == null) return;
  await model.pasteText(text);
}

/// Selects the whole scrollback, mirroring the xterm `SelectAllTextIntent`.
void selectTerminalAll(Terminal terminal, TerminalController controller) {
  final buffer = terminal.buffer;
  controller.setSelection(
    buffer.createAnchor(0, buffer.height - terminal.viewHeight),
    buffer.createAnchor(terminal.viewWidth, buffer.height - 1),
    mode: SelectionMode.line,
  );
}

/// Empties the visible terminal and its scrollback on this machine only.
///
/// The escapes go through [Terminal.write], the peer-to-view direction, because
/// sending them the other way types an escape sequence into the shell's input
/// line, which leaves the screen untouched. The peer keeps its own history.
void clearTerminalView(Terminal terminal, TerminalController controller) {
  // Anchored selection would point at lines the clear removes.
  controller.clearSelection();
  terminal.write(kTerminalClearSequence);
}

/// Owns the terminal text size of one page: the size to render, the base size
/// Reset returns to, and the change notification the page persists.
///
/// Keeping it out of the page state makes the decision testable and gives the
/// page one object to read instead of a size plus a cached style.
class TerminalFontSize {
  TerminalFontSize({
    required double baseSize,
    required String persistedValue,
    required void Function(double size) onChanged,
    TerminalStyle Function(double fontSize)? styleBuilder,
  })  : base = baseSize,
        size = terminalFontSizeFromOption(persistedValue, fallback: baseSize),
        _onChanged = onChanged,
        _styleBuilder = styleBuilder ?? _defaultTerminalStyle;

  /// Size Reset returns to: the xterm default, or the web font base.
  final double base;

  /// Current size, always inside [kTerminalFontSizeMin]..[kTerminalFontSizeMax].
  double size;

  final void Function(double size) _onChanged;

  final TerminalStyle Function(double fontSize) _styleBuilder;

  // Cached because xterm compares TerminalStyle by identity, so a fresh object
  // per build would relayout the terminal on every rebuild.
  TerminalStyle? _style;

  TerminalStyle get style => _style ??= _styleBuilder(size);

  /// Applies [newSize] and notifies the page, returning false when the size was
  /// already the requested one.
  bool apply(double newSize) {
    final clamped = clampTerminalFontSize(newSize);
    if (clamped == size) return false;
    size = clamped;
    _style = null;
    _onChanged(clamped);
    return true;
  }

  /// Steps by the zoom increment, clamped at both ends.
  bool zoom({required bool grow}) =>
      apply(stepTerminalFontSize(size, grow: grow));

  bool reset() => apply(base);
}

TerminalStyle _defaultTerminalStyle(double fontSize) =>
    TerminalStyle(fontSize: fontSize);

/// Runs one tool action against the session. Zoom entries act on [fontSize],
/// which the owning page reads back and persists.
Future<void> runTerminalToolAction(
  TerminalToolAction action, {
  required TerminalModel model,
  required TerminalFontSize fontSize,
}) async {
  switch (action) {
    case TerminalToolAction.copy:
      await copyTerminalSelection(model.terminal, model.terminalController);
    case TerminalToolAction.paste:
      await pasteTerminalClipboard(model);
    case TerminalToolAction.selectAll:
      selectTerminalAll(model.terminal, model.terminalController);
    case TerminalToolAction.clear:
      clearTerminalView(model.terminal, model.terminalController);
    case TerminalToolAction.zoomIn:
      fontSize.zoom(grow: true);
    case TerminalToolAction.zoomOut:
      fontSize.zoom(grow: false);
    case TerminalToolAction.zoomReset:
      fontSize.reset();
  }
}
