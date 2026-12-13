import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'boundary_lab.dart';
import 'pages/connection_page.dart';
import 'pages/diagnostics_page.dart';
import 'pages/storage_page.dart';
import 'pages/trash_page.dart';
import 'pages/transfers_page.dart';
import 'state/app_state.dart';
import 'state/deep_search_bridge.dart';
import 'src/rust/api/app_surface.dart' show installPanicHook, setDataRoot;
import 'src/rust/frb_generated.dart';

// T002: RUN_BOUNDARY_LAB=true turns the app into a self-driving probe
// harness (no UI, prints [LAB] lines, exits 0/1). Normal runs get the
// T012 slice-1 shell.
const _labAutoRun = bool.fromEnvironment(
  'RUN_BOUNDARY_LAB',
  defaultValue: false,
);

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  installPanicHook();
  await _initAppDataRoot();
  if (_labAutoRun) {
    final code = await runBoundaryLabAuto();
    exit(code);
  }
  _startRuntimeService();
  runApp(const BackblazeGuiApp());
}

/// T022 s1 — android data-dir seam. Android has no `$HOME`, so boot must
/// hand the Rust side its app-private data dir BEFORE anything reads the
/// db or the vault — this runs ahead of `runApp`, so the AppState boot
/// path (the connection page's first bridge call) always finds the root
/// already declared. Desktop keeps the XDG derivation (unset override).
/// A failure here is logged, not swallowed silently: the db open that
/// follows still fails loud with its own sentence.
Future<void> _initAppDataRoot() async {
  if (!Platform.isAndroid) return;
  final dir = await getApplicationSupportDirectory();
  try {
    await setDataRoot(dir: dir.path);
  } catch (error) {
    // Receipt-law friendly: debugPrint goes to logcat via the Dart side
    // (visible with `flutter logs`).
    debugPrint('[boot] setDataRoot(${dir.path}) failed: $error');
    rethrow;
  }
}

/// T022 s3 — foreground-service skeleton. Boot asks the platform to start
/// the FGS that will eventually host the engine; a start failure logs and
/// continues boot (item 6 later makes the degradation loud, so a blocked
/// start can never silently cost transfers).
void _startRuntimeService() {
  if (!Platform.isAndroid) return;
  const channel = MethodChannel('dev.seanriley.backblaze_gui/runtime');
  channel
      .invokeMethod<bool>('ensureNotificationPermission')
      .catchError((Object error) {
    debugPrint('[boot] notification-permission check failed: $error');
    return false;
  });
  channel.invokeMethod<bool>('startRuntimeService').catchError((Object error) {
    debugPrint('[boot] runtime service start failed: $error');
    return false;
  });
}

class BackblazeGuiApp extends StatelessWidget {
  const BackblazeGuiApp({super.key});

  @override
  Widget build(BuildContext context) {
    // T018 s3 bridge — install the deep-search realization at boot. The
    // service reads the live connection handle at start time; tests stay
    // inert because they never install it.
    final appState = AppState();
    appState.deepSearchService = BridgeDeepSearchService(
      () => appState.connection,
    );
    return AppStateScope(
      notifier: appState,
      child: Builder(
        builder: (context) {
          final state = AppStateScope.of(context, listen: false);
          return AnimatedBuilder(
            animation: state,
            builder: (context, _) => MaterialApp(
              title: 'backblaze_gui',
              theme: ThemeData(
                useMaterial3: true,
                colorScheme: ColorScheme.fromSeed(seedColor: Colors.brown),
              ),
              darkTheme: ThemeData(
                useMaterial3: true,
                brightness: Brightness.dark,
                colorScheme: ColorScheme.fromSeed(
                  seedColor: Colors.brown,
                  brightness: Brightness.dark,
                ),
              ),
              themeMode: state.themeMode,
              home: const AppShell(),
            ),
          );
        },
      ),
    );
  }
}

/// Desktop-first shell: rail navigation, five destinations — connect,
/// browse, transfers (the T012 slice-2 engine view), trash (the T028
/// slice-4 recycle bin), and diagnostics (the T002 boundary lab kept as
/// engine plumbing).
class AppShell extends StatefulWidget {
  const AppShell({super.key});

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> {
  int _index = 0;
  bool _vaultBootstrapped = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Vault probe + saved list + single-connection auto-restore (T012
    // slice 3). Once per shell; failures land in state.vaultError.
    if (!_vaultBootstrapped) {
      _vaultBootstrapped = true;
      // The first initVault step touches notifyListeners — the call must
      // start after the frame, never mid-build.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        AppStateScope.of(context, listen: false).initVault();
      });
    }
  }

  static const _pages = [
    ConnectionPage(),
    StoragePage(),
    TransfersPage(),
    TrashPage(),
    DiagnosticsPage(),
  ];
  static const _labels = [
    'Connection',
    'Storage',
    'Transfers',
    'Trash',
    'Diagnostics',
  ];
  static const _icons = [
    Icons.link_outlined,
    Icons.folder_outlined,
    Icons.swap_vert_outlined,
    Icons.delete_outline,
    Icons.science_outlined,
  ];
  static const _selectedIcons = [
    Icons.link,
    Icons.folder,
    Icons.swap_vert,
    Icons.delete,
    Icons.science,
  ];

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    return Scaffold(
      appBar: AppBar(
        title: Text('${_labels[_index]} — backblaze_gui'),
        actions: [
          IconButton(
            tooltip: 'Cycle theme (light → dark → system)',
            icon: switch (state.themeMode) {
              ThemeMode.light => const Icon(Icons.light_mode_outlined),
              ThemeMode.dark => const Icon(Icons.dark_mode_outlined),
              ThemeMode.system => const Icon(
                Icons.settings_brightness_outlined,
              ),
            },
            onPressed: state.toggleTheme,
          ),
        ],
      ),
      body: Row(
        children: [
          NavigationRail(
            selectedIndex: _index,
            onDestinationSelected: (i) => setState(() => _index = i),
            labelType: NavigationRailLabelType.all,
            destinations: [
              for (var i = 0; i < _labels.length; i++)
                NavigationRailDestination(
                  icon: Icon(_icons[i]),
                  selectedIcon: Icon(_selectedIcons[i]),
                  label: Text(_labels[i]),
                ),
            ],
          ),
          const VerticalDivider(width: 1),
          Expanded(child: _pages[_index]),
        ],
      ),
    );
  }
}
