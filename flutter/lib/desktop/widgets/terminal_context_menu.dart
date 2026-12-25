import 'package:flutter/material.dart';
import 'package:get/get.dart';

import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/terminal_copy_shortcut.dart';
import 'package:flutter_hbb/models/terminal_model.dart';
import 'package:flutter_hbb/models/terminal_tool_actions.dart';

import 'material_mod_popup_menu.dart' as mod_menu;
import 'popup_menu.dart';

const _menuPadding = EdgeInsets.only(left: 8.0, right: 5.0);

/// Right-click menu for the desktop terminal view.
///
/// [label] resolves the entry text. It defaults to [translate] and stays
/// injectable because translations are served by the native bridge, which is
/// not available to widget tests.
Future<void> showTerminalContextMenu({
  required BuildContext context,
  required Offset position,
  required TerminalModel model,
  required TerminalFontSize fontSize,
  String Function(String) label = translate,
}) async {
  final hasSelection =
      terminalSelectedText(model.terminal, model.terminalController) != null;

  Future<void> run(TerminalToolAction action) =>
      runTerminalToolAction(action, model: model, fontSize: fontSize);

  final entries = <MenuEntryBase<String>>[
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Copy to clipboard'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.copy),
      enabled: hasSelection.obs,
      padding: _menuPadding,
    ),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Paste'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.paste),
      padding: _menuPadding,
    ),
    MenuEntryDivider<String>(),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Select All'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.selectAll),
      padding: _menuPadding,
    ),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Clear'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.clear),
      padding: _menuPadding,
    ),
    MenuEntryDivider<String>(),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Increase font size'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.zoomIn),
      padding: _menuPadding,
    ),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Decrease font size'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.zoomOut),
      padding: _menuPadding,
    ),
    MenuEntryButton<String>(
      childBuilder: (style) => Text(label('Reset font size'), style: style),
      dismissOnClicked: true,
      proc: () => run(TerminalToolAction.zoomReset),
      padding: _menuPadding,
    ),
  ];

  await mod_menu.showMenu<String>(
    context: context,
    position: RelativeRect.fromLTRB(
        position.dx, position.dy, position.dx, position.dy),
    items: entries
        .map((e) => e.build(
              context,
              const MenuConfig(
                commonColor: CustomPopupMenuTheme.commonColor,
                height: CustomPopupMenuTheme.height,
                dividerHeight: CustomPopupMenuTheme.dividerHeight,
              ),
            ))
        .expand((i) => i)
        .toList(),
    elevation: 8,
  );
}
