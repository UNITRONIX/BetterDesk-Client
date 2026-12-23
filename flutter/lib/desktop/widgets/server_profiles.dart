import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:flutter_hbb/models/user_model.dart';
import 'package:flutter_hbb/mobile/widgets/dialog.dart';
import 'package:get/get.dart';

const String kServerProfileManageKey = '__manage__';

class ServerProfileEntry {
  final String name;
  final String title;
  final bool builtin;
  final String host;
  final String key;
  final String api;
  final String relay;

  ServerProfileEntry(
      {this.name = '',
      this.title = '',
      this.builtin = false,
      this.host = '',
      this.key = '',
      this.api = '',
      this.relay = ''});

  factory ServerProfileEntry.fromJson(Map<String, dynamic> json) =>
      ServerProfileEntry(
        name: (json['name'] ?? '').toString(),
        title: (json['title'] ?? '').toString(),
        builtin: json['builtin'] == true,
        host: (json['host'] ?? '').toString(),
        key: (json['key'] ?? '').toString(),
        api: (json['api'] ?? '').toString(),
        relay: (json['relay'] ?? '').toString(),
      );

  Map<String, dynamic> toJson() => {
        'name': name,
        'title': title,
        'builtin': builtin,
        'host': host,
        'key': key,
        'api': api,
        'relay': relay,
      };

  /// The built-in entry is keyed by the empty default name and labelled by its
  /// user-supplied title, so it can be renamed without colliding with a saved
  /// profile.
  String get label => builtin
      ? (title.isEmpty ? translate('Default profile') : title)
      : name;

  String get summary =>
      host.isEmpty ? translate('Default server (built-in)') : host;
}

class ServerProfilesState {
  final List<ServerProfileEntry> profiles;
  final String active;
  final bool drift;
  final bool ok;
  final String error;

  ServerProfilesState(
      {required this.profiles,
      required this.active,
      this.drift = false,
      this.ok = true,
      this.error = ''});

  ServerProfileEntry? get activeProfile =>
      drift ? null : profiles.firstWhereOrNull((p) => p.name == active);

  String get activeLabel => activeProfile?.label ?? '';
}

/// Drift means the live options belong to no stored profile, so no row may show
/// the check mark even though the built-in one is keyed by the empty name.
bool _isActiveRow(ServerProfilesState state, ServerProfileEntry profile) =>
    !state.drift && profile.name == state.active;

ServerProfilesState _parseProfilesResult(dynamic result) {
  if (result is Map<String, dynamic> && result['ok'] == true) {
    final profiles = <ServerProfileEntry>[];
    final list = result['profiles'];
    if (list is List) {
      for (final e in list.whereType<Map<String, dynamic>>()) {
        profiles.add(ServerProfileEntry.fromJson(e));
      }
    }
    return ServerProfilesState(
        profiles: profiles,
        active: (result['active'] ?? '').toString(),
        drift: result['drift'] == true);
  }
  final error = result is Map<String, dynamic>
      ? (result['error'] ?? '').toString()
      : '';
  return ServerProfilesState(
      profiles: [], active: '', ok: false, error: error);
}

Future<ServerProfilesState> loadServerProfiles() async {
  try {
    final raw = await bind.mainGetCommon(key: 'server-profile-list');
    return _parseProfilesResult(jsonDecode(raw));
  } catch (e) {
    debugPrint('loadServerProfiles failed: $e');
    return ServerProfilesState(profiles: [], active: '', ok: false);
  }
}

Future<ServerProfilesState> runServerProfileCommand(
    Map<String, dynamic> command) async {
  try {
    // The mutation runs on the setter surface; the getter only pops its result.
    await bind.mainSetCommon(
        key: 'server-profile-exec', value: jsonEncode(command));
    final raw = await bind.mainGetCommon(key: 'server-profile-result');
    return _parseProfilesResult(jsonDecode(raw));
  } catch (e) {
    debugPrint('runServerProfileCommand failed: $e');
    return ServerProfilesState(profiles: [], active: '', ok: false);
  }
}

/// Name of the profile the live options belong to, shown beside the switcher.
/// Empty while no profile owns them (changed outside the feature).
final serverProfileActiveLabel = ''.obs;

Future<void> refreshServerProfileActiveLabel({int attempt = 0}) async {
  final state = await loadServerProfiles();
  if (!state.ok) return;
  serverProfileActiveLabel.value = state.activeLabel;
  // Until the service options reach the UI no profile can own them, and the
  // built-in snapshot is not stored yet, so retry briefly instead of leaving
  // the switcher unnamed after startup.
  if (attempt < 3 && serverProfileActiveLabel.value.isEmpty) {
    unawaited(Future.delayed(const Duration(seconds: 1),
        () => refreshServerProfileActiveLabel(attempt: attempt + 1)));
  }
}

/// The mediator reconnects to the new server on its own after the option write.
/// Flip the readiness pill right away so the switch looks like a reconnect
/// instead of a stale "Ready" until the next status poll lands.
void _reflectServerSwitch(ServerProfilesState state) {
  if (!state.ok) return;
  stateGlobal.svcStatus.value = SvcStatus.connecting;
  unawaited(bind.mainCheckConnectStatus());
  serverProfileActiveLabel.value = state.activeLabel;
}

Future<bool> _hasActiveSessions() async =>
    await bind.mainGetCommon(key: 'server-profile-has-active-sessions') ==
    'true';

/// Mirrors `setServerConfig()` in the server settings dialog: the logout against
/// the old API server must finish before the models are refreshed.
Future<void> _logoutIfApiServerChanged(String oldApiServer) async {
  final newApiServer = await bind.mainGetApiServer();
  if (oldApiServer.isNotEmpty &&
      oldApiServer != newApiServer &&
      gFFI.userModel.isLogin) {
    await gFFI.userModel.logOut(apiServer: oldApiServer);
  }
}

String _commandErrorMessage(ServerProfilesState state, String fallbackKey) {
  // Raw Rust diagnostics are internal text; keep them out of the UI.
  if (state.error.isNotEmpty) {
    debugPrint('server profile command failed: ${state.error}');
  }
  return translate(fallbackKey);
}

Future<bool> _confirmEndSessionsAndSwitch() async {
  // The dialog future completes with the close() result; dismissal (mask,
  // back, teardown) yields null, which counts as cancel.
  final result = await gFFI.dialogManager.show<bool>((setState, close, context) {
    return CustomAlertDialog(
      title: Text(translate('Switch server profile')),
      content: Text(
          translate('Switching servers will end the current connection. Continue?')),
      actions: [
        dialogButton('Cancel', onPressed: () => close(false), isOutline: true),
        dialogButton('OK', onPressed: () => close(true)),
      ],
      onCancel: () => close(false),
    );
  });
  return result == true;
}

Future<bool> _confirmDeleteProfile() async {
  final result = await gFFI.dialogManager.show<bool>((setState, close, context) {
    return CustomAlertDialog(
      title: Text(translate('Delete profile')),
      content: Text(translate('Delete server profile? This cannot be undone.')),
      actions: [
        dialogButton('Cancel', onPressed: () => close(false), isOutline: true),
        dialogButton('Delete', onPressed: () => close(true)),
      ],
      onCancel: () => close(false),
    );
  });
  return result == true;
}

/// Mirrors `setServerConfig()` (common.dart:3625): each non-empty host is
/// probed with `mainTestIfValidServer`, whose return value is a translation
/// key ("" = reachable). Shows the busy dialog while probing.
Future<bool> _testProfileServers(ServerProfileEntry profile) async {
  final tag = gFFI.dialogManager.showLoading(translate('Waiting'));
  String err = '';
  if (profile.host.isNotEmpty) {
    err = translate(await bind.mainTestIfValidServer(
        server: profile.host, testWithProxy: true));
  }
  if (err.isEmpty && profile.relay.isNotEmpty) {
    err = translate(await bind.mainTestIfValidServer(
        server: profile.relay, testWithProxy: true));
  }
  gFFI.dialogManager.dismissByTag(tag);
  if (err.isNotEmpty) {
    showToast(err);
    return false;
  }
  return true;
}

/// Switches to [name] (empty = built-in profile). Confirms first when outgoing
/// sessions are active; the apply closes them via the existing session-close
/// path, logs out of a changed API server, then refreshes the models.
Future<bool> switchServerProfile(String name) async {
  final current = await loadServerProfiles();
  if (!current.ok) {
    showToast(
        _commandErrorMessage(current, 'Could not switch server profile'));
    return false;
  }
  // The built-in entry is always present after the list call, including for the
  // empty default key.
  final profile = current.profiles.firstWhereOrNull((p) => p.name == name);
  if (profile == null) {
    showToast(translate('Could not switch server profile'));
    return false;
  }
  // Reachability first: a typo'd host must not be written to the live options
  // (and end sessions) without the dialog-style error (spec: apply-time check).
  if (!await _testProfileServers(profile)) {
    return false;
  }
  if (await _hasActiveSessions() && !await _confirmEndSessionsAndSwitch()) {
    return false;
  }
  final oldApiServer = await bind.mainGetApiServer();
  final result = await runServerProfileCommand({'op': 'apply', 'name': name});
  if (!result.ok) {
    showToast(_commandErrorMessage(result, 'Could not switch server profile'));
    return false;
  }
  await _logoutIfApiServerChanged(oldApiServer);
  unawaited(UserModel.updateOtherModels());
  _reflectServerSwitch(result);
  showToast(translate('Successful'));
  return true;
}

/// Compact switcher in the main tab bar, ahead of the Settings entry: the live
/// server's profile name plus the saved profiles. Hidden when the ID server
/// option is locked by policy.
class ServerProfilesButton extends StatefulWidget {
  const ServerProfilesButton({Key? key}) : super(key: key);

  @override
  State<ServerProfilesButton> createState() => _ServerProfilesButtonState();
}

class _ServerProfilesButtonState extends State<ServerProfilesButton> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance
        .addPostFrameCallback((_) => refreshServerProfileActiveLabel());
  }

  @override
  Widget build(BuildContext context) {
    if (isOptionFixed('custom-rendezvous-server')) {
      return const Offstage();
    }
    final tabbar = MyTheme.tabbar(context);
    return Obx(() {
      final label = serverProfileActiveLabel.value;
      // Builder keeps a stable context for anchoring the menu; a GlobalKey made
      // here would be rebuilt away on every parent rebuild.
      return Builder(
        builder: (buttonContext) => Tooltip(
          message: translate('Server profiles'),
          waitDuration: const Duration(seconds: 1),
          child: InkWell(
            hoverColor: tabbar.hoverColor,
            onTap: () => _openMenu(buttonContext),
            child: SizedBox(
              height: 27,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 6),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(Icons.dns_outlined,
                        size: 14, color: tabbar.unSelectedIconColor),
                    const SizedBox(width: 4),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 150),
                      child: Text(
                        label,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                            fontSize: 12, color: tabbar.unSelectedTextColor),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    });
  }

  Future<void> _openMenu(BuildContext context) async {
    // Capture the anchor box synchronously before any await.
    final box = context.findRenderObject();
    final state = await loadServerProfiles();
    if (!state.ok) {
      showToast(
          _commandErrorMessage(state, 'Could not update server profiles'));
    } else {
      serverProfileActiveLabel.value = state.activeLabel;
    }
    if (box is! RenderBox || !box.hasSize) return;
    final position = box.localToGlobal(Offset.zero);
    final size = box.size;
    final selected = await showMenu<String>(
      context: context,
      position: RelativeRect.fromLTRB(position.dx, position.dy + size.height,
          position.dx + size.width, position.dy),
      items: [
        for (final profile in state.profiles)
          PopupMenuItem<String>(
            value: profile.name,
            child: _menuEntry(profile.label, _isActiveRow(state, profile)),
          ),
        const PopupMenuDivider(),
        PopupMenuItem<String>(
          value: kServerProfileManageKey,
          child: _menuEntry(translate('Manage server profiles…'), false),
        ),
      ],
    );
    if (selected == null) return;
    if (selected == kServerProfileManageKey) {
      // The dialog manager shows asynchronously; nothing to await here.
      showServerProfilesDialog();
      return;
    }
    if (!state.drift && selected == state.active) return;
    await switchServerProfile(selected);
  }

  Widget _menuEntry(String label, bool isActive) {
    return SizedBox(
      width: 220,
      child: Row(
        children: [
          SizedBox(
            width: 24,
            child: isActive ? const Icon(Icons.check, size: 18) : null,
          ),
          Flexible(
            child: Text(label, overflow: TextOverflow.ellipsis),
          ),
        ],
      ),
    );
  }
}

/// Edits the built-in profile through the standard server settings dialog, which
/// owns the validation and the option writes, and mirrors the result back into
/// the profile so switching to it restores these values.
void _openDefaultProfileEditor(ServerProfileEntry profile,
    {VoidCallback? onChanged}) {
  final nameCtrl = TextEditingController(text: profile.title);
  showServerSettingsWithValue(
      ServerConfig(
          idServer: profile.host,
          relayServer: profile.relay,
          apiServer: profile.api,
          key: profile.key),
      gFFI.dialogManager,
      (_) async {
        Map<String, dynamic> options = {};
        try {
          options = jsonDecode(await bind.mainGetOptions());
        } catch (e) {
          debugPrint('mainGetOptions failed: $e');
        }
        final live = ServerConfig.fromOptions(options);
        final result = await runServerProfileCommand({
          'op': 'upsert',
          'profile': ServerProfileEntry(
            builtin: true,
            title: nameCtrl.text.trim(),
            host: live.idServer,
            relay: live.relayServer,
            api: live.apiServer,
            key: live.key,
          ).toJson()
        });
        if (!result.ok) {
          showToast(_commandErrorMessage(
              result, 'Could not update server profiles'));
        } else {
          _reflectServerSwitch(result);
        }
        onChanged?.call();
      },
      profileNameCtrl: nameCtrl);
}

/// Profile list with edit and delete actions, reached from the switcher menu and
/// from the Network settings entry. The built-in profile has no delete action:
/// it is the server configured outside the profiles feature.
void showServerProfilesDialog({VoidCallback? onChanged}) {
  // Outside the builder on purpose: OverlayDialogManager renders the dialog
  // through a StatefulBuilder, so every setState re-runs the builder closure and
  // locals declared there would reset to "not loaded yet" on each rebuild.
  var state = ServerProfilesState(profiles: [], active: '');
  var loaded = false;
  var loading = false;
  var editing = false;
  var editingExisting = false;
  var msg = '';
  final formKey = GlobalKey<FormState>();
  final nameCtrl = TextEditingController();
  final idCtrl = TextEditingController();
  final relayCtrl = TextEditingController();
  final apiCtrl = TextEditingController();
  final keyCtrl = TextEditingController();

  gFFI.dialogManager.show((setState, close, context) {
    void applyState(ServerProfilesState next) {
      state = next;
      loaded = true;
      loading = false;
      if (next.ok) {
        serverProfileActiveLabel.value = next.activeLabel;
      }
      onChanged?.call();
    }

    void openForm({ServerProfileEntry? profile}) {
      nameCtrl.text = profile?.name ?? '';
      idCtrl.text = profile?.host ?? '';
      relayCtrl.text = profile?.relay ?? '';
      apiCtrl.text = profile?.api ?? '';
      keyCtrl.text = profile?.key ?? '';
      setState(() {
        msg = '';
        editing = true;
        editingExisting = profile != null;
      });
    }

    if (!loaded && !loading) {
      loading = true;
      loadServerProfiles().then((s) {
        applyState(s);
        setState(() {});
      });
    }

    Future<void> saveProfile() async {
      if (!(formKey.currentState?.validate() ?? false)) return;
      String removeEndSlash(String input) {
        input = input.trim();
        while (input.endsWith('/')) {
          input = input.substring(0, input.length - 1);
        }
        return input;
      }

      final entry = ServerProfileEntry(
        name: nameCtrl.text.trim(),
        host: removeEndSlash(idCtrl.text),
        relay: removeEndSlash(relayCtrl.text),
        api: removeEndSlash(apiCtrl.text),
        key: keyCtrl.text.trim(),
      );
      // Rust re-applies the save when the name targets the active profile —
      // reached via edit AND via "Add profile" reusing that name — so run the
      // same reachability probe and session warning the dropdown switch does.
      final affectsActive = entry.name == state.active && !state.drift;
      if (affectsActive) {
        if (!await _testProfileServers(entry)) {
          return;
        }
        if (await _hasActiveSessions() &&
            !await _confirmEndSessionsAndSwitch()) {
          return;
        }
      }
      final oldApiServer = affectsActive ? await bind.mainGetApiServer() : '';
      final result = await runServerProfileCommand(
          {'op': 'upsert', 'profile': entry.toJson()});
      if (!result.ok) {
        setState(() => msg = _commandErrorMessage(
            result, 'Invalid server configuration'));
        return;
      }
      applyState(result);
      setState(() => editing = false);
      if (affectsActive) {
        _reflectServerSwitch(result);
        await _logoutIfApiServerChanged(oldApiServer);
        unawaited(UserModel.updateOtherModels());
      }
    }

    Future<void> deleteProfile(ServerProfileEntry profile) async {
      if (!await _confirmDeleteProfile()) return;
      // Deleting the active profile falls back to the built-in defaults, which
      // ends sessions; let the old-API logout run afterwards.
      final isActive = !state.drift && profile.name == state.active;
      final oldApiServer = isActive ? await bind.mainGetApiServer() : '';
      final result =
          await runServerProfileCommand({'op': 'delete', 'name': profile.name});
      if (!result.ok) {
        showToast(
            _commandErrorMessage(result, 'Could not update server profiles'));
        return;
      }
      applyState(result);
      if (isActive) {
        _reflectServerSwitch(result);
        await _logoutIfApiServerChanged(oldApiServer);
        unawaited(UserModel.updateOtherModels());
      }
    }

    Widget formField(String label, TextEditingController controller,
        {String? Function(String?)? validator,
        bool autofocus = false,
        bool enabled = true}) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(
          children: [
            SizedBox(
              width: 120,
              child: Text(label),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: TextFormField(
                controller: controller,
                autofocus: autofocus,
                enabled: enabled,
                autovalidateMode: AutovalidateMode.onUserInteraction,
                validator: validator,
                decoration: const InputDecoration(
                    isDense: true, contentPadding: EdgeInsets.symmetric(horizontal: 8, vertical: 12)),
              ).workaroundFreezeLinuxMint(),
            ),
          ],
        ),
      );
    }

    Widget buildForm() {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // The name keys the profile (and the active marker), so editing an
          // existing profile changes its servers, not its name.
          formField(
            translate('Profile name'),
            nameCtrl,
            autofocus: true,
            enabled: !editingExisting,
            validator: (v) => (v == null || v.trim().isEmpty)
                ? translate('Invalid server configuration')
                : null,
          ),
          formField(
            translate('ID Server'),
            idCtrl,
            validator: (v) => (v == null || v.trim().isEmpty)
                ? translate('Invalid server configuration')
                : null,
          ),
          formField(translate('Relay Server'), relayCtrl),
          formField(translate('API Server'), apiCtrl, validator: (v) {
            if (v != null && v.isNotEmpty) {
              if (!(v.startsWith('http://') || v.startsWith('https://'))) {
                return translate('invalid_http');
              }
            }
            return null;
          }),
          formField('Key', keyCtrl),
          if (msg.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(msg, style: const TextStyle(color: Colors.red)),
            ),
        ],
      );
    }

    Widget buildList() {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (!loaded)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 12),
              child: LinearProgressIndicator(),
            ),
          // A store the running build cannot read (or a reply that never came)
          // must not leave the panel blank with only an "Add profile" button.
          if (loaded && !state.ok)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Text(translate('Could not update server profiles')),
            ),
          for (final profile in state.profiles)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Row(
                children: [
                  SizedBox(
                    width: 24,
                    child: _isActiveRow(state, profile)
                        ? Tooltip(
                            message: translate('Active profile'),
                            child: const Icon(Icons.check, size: 18),
                          )
                        : null,
                  ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(profile.label,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontWeight: FontWeight.bold)),
                        Text(profile.summary,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: 12)),
                      ],
                    ),
                  ),
                  IconButton(
                    icon: const Icon(Icons.edit_outlined, size: 18),
                    tooltip: translate('Edit profile'),
                    onPressed: () {
                      if (profile.builtin) {
                        // The standard dialog owns the server fields, so it
                        // replaces this list instead of stacking on it.
                        close();
                        _openDefaultProfileEditor(profile, onChanged: onChanged);
                      } else {
                        openForm(profile: profile);
                      }
                    },
                  ),
                  if (!profile.builtin)
                    IconButton(
                      icon: const Icon(Icons.delete_outline, size: 18),
                      tooltip: translate('Delete profile'),
                      onPressed: () => deleteProfile(profile),
                    ),
                ],
              ),
            ),
        ],
      );
    }

    return CustomAlertDialog(
      title: Text(translate('Server profiles')),
      content: ConstrainedBox(
        constraints: const BoxConstraints(minWidth: 500, minHeight: 120),
        child: Form(
          key: formKey,
          child: editing
              ? buildForm()
              : ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 400),
                  child: SingleChildScrollView(child: buildList()),
                ),
        ),
      ),
      actions: [
        if (!editing)
          dialogButton('Cancel', onPressed: close, isOutline: true)
        else
          dialogButton('Cancel',
              onPressed: () => setState(() {
                    editing = false;
                    msg = '';
                  }),
              isOutline: true),
        if (!editing)
          dialogButton('Add profile', onPressed: () => openForm())
        else
          dialogButton('OK', onPressed: saveProfile),
      ],
      onCancel: close,
    );
  });
}
