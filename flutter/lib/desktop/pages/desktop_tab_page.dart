import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/desktop_home_page.dart';
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/desktop/widgets/server_profiles.dart';
import 'package:flutter_hbb/desktop/widgets/tabbar_widget.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:get/get.dart';
import 'package:window_manager/window_manager.dart';
// import 'package:flutter/services.dart';

import '../../common/shared_state.dart';
import '../../utils/multi_window_manager.dart';

class DesktopTabPage extends StatefulWidget {
  const DesktopTabPage({Key? key}) : super(key: key);

  @override
  State<DesktopTabPage> createState() => _DesktopTabPageState();

  static void onAddSetting(
      {SettingsTabKey initialPage = SettingsTabKey.general}) {
    if (bind.isIncomingOnly() || bind.isDisableSettings()) {
      return;
    }
    try {
      DesktopTabController tabController = Get.find<DesktopTabController>();
      tabController.add(TabInfo(
          key: kTabLabelSettingPage,
          label: kTabLabelSettingPage,
          selectedIcon: Icons.build_sharp,
          unselectedIcon: Icons.build_outlined,
          page: DesktopSettingPage(
            key: const ValueKey(kTabLabelSettingPage),
            initialTabkey: initialPage,
          )));
    } catch (e) {
      debugPrintStack(label: '$e');
    }
  }
}

class _DesktopTabPageState extends State<DesktopTabPage> {
  final tabController = DesktopTabController(tabType: DesktopTabType.main);
  bool? _lastIncomingOnly;

  _DesktopTabPageState() {
    RemoteCountState.init();
    Get.put<DesktopTabController>(tabController);
    tabController.add(TabInfo(
        key: kTabLabelHomePage,
        label: kTabLabelHomePage,
        selectedIcon: Icons.home_sharp,
        unselectedIcon: Icons.home_outlined,
        closable: false,
        page: DesktopHomePage(
          key: const ValueKey(kTabLabelHomePage),
        )));
    if (bind.isIncomingOnly()) {
      tabController.onSelected = (key) {
        if (key == kTabLabelHomePage) {
          windowManager.setSize(getIncomingOnlyHomeSize());
          setResizable(false);
        } else {
          windowManager.setSize(getIncomingOnlySettingsSize());
          setResizable(true);
        }
      };
    }
  }

  Future<void> _syncMainWindowForMode(bool incomingOnly,
      {bool leavingIncomingOnly = false}) async {
    if (incomingOnly) {
      setResizable(false);
      await windowManager.setSize(getIncomingOnlyHomeSize());
      return;
    }
    // Incoming-only leaves a fixed ~280px unresizable window; restore a usable
    // main size when leaving that mode or when a saved position is still tiny.
    setResizable(true);
    final size = await windowManager.getSize();
    if (leavingIncomingOnly || size.width < 700 || size.height < 500) {
      await windowManager.setSize(const Size(800, 600));
      await windowManager.center();
      await saveWindowPosition(WindowType.Main, flush: true);
    }
  }

  @override
  void initState() {
    super.initState();
    // HardwareKeyboard.instance.addHandler(_handleKeyEvent);
  }

  /*
  bool _handleKeyEvent(KeyEvent event) {
    if (!mouseIn && event is KeyDownEvent) {
      print('key down: ${event.logicalKey}');
      shouldBeBlocked(_block, canBeBlocked);
    }
    return false; // allow it to propagate
  }
  */

  @override
  void dispose() {
    // HardwareKeyboard.instance.removeHandler(_handleKeyEvent);
    Get.delete<DesktopTabController>();

    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Obx(() {
      final _ = stateGlobal.connectionModeRevision.value;
      final isIncomingOnly = bind.isIncomingOnly();
      if (_lastIncomingOnly != isIncomingOnly) {
        final leavingIncomingOnly = _lastIncomingOnly == true && !isIncomingOnly;
        _lastIncomingOnly = isIncomingOnly;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          _syncMainWindowForMode(isIncomingOnly,
              leavingIncomingOnly: leavingIncomingOnly);
        });
      }
      if (isIncomingOnly) {
        tabController.onSelected = (key) {
          if (key == kTabLabelHomePage) {
            windowManager.setSize(getIncomingOnlyHomeSize());
            setResizable(false);
          } else {
            windowManager.setSize(getIncomingOnlySettingsSize());
            setResizable(true);
          }
        };
      } else {
        tabController.onSelected = null;
      }
      // Do not key the whole tab shell on connectionModeRevision: remounting
      // disposes open Settings pages and leaves an empty content pane after
      // normal ↔ incoming-only toggles. Mode changes only need onSelected /
      // window-size sync above.
      final tabWidget = Scaffold(
              backgroundColor: Theme.of(context).colorScheme.background,
              body: DesktopTab(
                controller: tabController,
                tail: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    // Ahead of the Settings entry so the switcher cannot be
                    // confused with the per-device menu next to the ID.
                    if (!isIncomingOnly) const ServerProfilesButton(),
                    Offstage(
                      offstage: isIncomingOnly || bind.isDisableSettings(),
                      child: ActionIcon(
                        message: 'Settings',
                        icon: IconFont.menu,
                        onTap: DesktopTabPage.onAddSetting,
                        isClose: false,
                      ),
                    ),
                  ],
                ),
              ));
      return isMacOS || kUseCompatibleUiMode
          ? tabWidget
          : DragToResizeArea(
              resizeEdgeSize: stateGlobal.resizeEdgeSize.value,
              enableResizeEdges: windowManagerEnableResizeEdges,
              child: tabWidget,
            );
    });
  }
}
