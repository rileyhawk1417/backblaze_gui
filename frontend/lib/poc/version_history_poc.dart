import 'dart:io' show Platform;
import 'package:flutter/material.dart';

import '../util/format.dart';

/// T017 UI POC (2026-12-07 design pass: locked as DIRECTION ONLY — a proof
/// of concept gets eyeballed before the full slice builds).
///
/// Renders the version-history surface for ONE synthetic data set in BOTH
/// info concepts the user named:
///   - row mode  (concept A): tap a version row → it expands inline into
///     that version's info list with its verbs;
///   - panel mode (concept B): version rows on the left, the selected
///     version's info in a RIGHT-HAND section rendered as a list;
///   - dialog mode: the launcher page that opens the SAME content inside a
///     real Flutter dialog at production constraints — the crammed-dialog
///     density check happens HERE.
///
/// Everything is synthetic; no engine, no AppState, no bridge. Verb wiring
/// demonstrates the locked language laws: restore never overrides (it ADDS a
/// visible row — accumulation), the already-current content case disables
/// restore, two-step permanent delete names the exact key + version count +
/// storage-won bytes, hidden versions render honestly, and the
/// truncated-walk banner has a slot.
void main(List<String> args) {
  WidgetsFlutterBinding.ensureInitialized();
  // Mode source: argv first (flutter run -- row), env fallback (POC_MODE=panel
  // before the built binary) — the env path is what the screenshot runner uses.
  final envMode = Platform.environment['POC_MODE'] ?? '';
  final mode = switch (args) {
    _ when args.contains('panel') || envMode == 'panel' => PocMode.panel,
    _ when args.contains('dialog') || envMode == 'dialog' => PocMode.dialog,
    _ => PocMode.row,
  };
  final dark =
      args.contains('--dark') || Platform.environment['POC_DARK'] == '1';
  final autoOpen = Platform.environment['POC_DIALOG_AUTO'] == '1';
  runApp(PocApp(mode: mode, dark: dark, autoOpenDialog: autoOpen));
}

enum PocMode { row, panel, dialog }

class PocVersion {
  const PocVersion({
    required this.fileId,
    required this.action,
    required this.uploadedAt,
    required this.sizeBytes,
    required this.sha1,
    this.hidden = false,
    this.alreadyCurrent = false,
  });

  final String fileId;
  final String action; // upload | hide
  final DateTime uploadedAt;
  final BigInt sizeBytes;
  final String sha1;
  final bool hidden;
  final bool alreadyCurrent;
}

/// Freshest first — the walk returns newest-first; a restore lands a new row
/// at the top (accumulation made visible).
List<PocVersion> pocSyntheticVersions() => [
  PocVersion(
    fileId: '4_v7_keynote_head',
    action: 'upload',
    uploadedAt: _headTime,
    sizeBytes: BigInt.from(3250585),
    sha1: 'e4c1f8b2a7d9006b5c31f2a90f8d7e6b5a4c3d21',
  ),
  // Same content as the head (same sha1): demonstrates the disabled
  // restore with "already the current content" honesty.
  PocVersion(
    fileId: '4_v6_keynote',
    action: 'upload',
    uploadedAt: _v6Time,
    sizeBytes: BigInt.from(3250585),
    sha1: 'e4c1f8b2a7d9006b5c31f2a90f8d7e6b5a4c3d21',
    alreadyCurrent: true,
  ),
  PocVersion(
    fileId: '4_v5_keynote',
    action: 'upload',
    uploadedAt: _v5Time,
    sizeBytes: BigInt.from(3180007),
    sha1: '9b2e7c4a1d80f3e6b5a4c3d21e9b8c7a6d5f4e30',
  ),
  PocVersion(
    fileId: '4_v4_keynote',
    action: 'hide',
    uploadedAt: _v4Time,
    sizeBytes: BigInt.zero,
    sha1: '0000000000000000000000000000000000000000',
    hidden: true,
  ),
  PocVersion(
    fileId: '4_v3_keynote',
    action: 'upload',
    uploadedAt: _v3Time,
    sizeBytes: BigInt.from(4283219),
    sha1: '1f3d5b7a9c0e2f4a6b8c0d1e2f3a4b5c6d7e8f90',
  ),
  PocVersion(
    fileId: '4_v2_keynote',
    action: 'upload',
    uploadedAt: _v2Time,
    sizeBytes: BigInt.from(4283219),
    sha1: '0e2f4a6b8c0d1e2f3a4b5c6d7e8f901f3d5b7a9c',
  ),
  PocVersion(
    fileId: '4_v1_keynote',
    action: 'upload',
    uploadedAt: _v1Time,
    sizeBytes: BigInt.from(10485760),
    sha1: 'd5b7a9c0e2f4a6b8c0d1e2f3a4b5c6d7e8f901f3',
  ),
];

DateTime _ms(int ms) => DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);

final _headTime = _ms(1796407920000);
final _v6Time = _ms(1796118000000);
final _v5Time = _ms(1795816980000);
final _v4Time = _ms(1795817580000);
final _v3Time = _ms(1795164900000);
final _v2Time = _ms(1794238200000);
final _v1Time = _ms(1793185320000);

class PocApp extends StatelessWidget {
  const PocApp({
    super.key,
    required this.mode,
    this.dark = false,
    this.autoOpenDialog = false,
  });

  final PocMode mode;
  final bool dark;

  /// Only the screenshot runner sets this: dialog mode opens its dialog on
  /// its own so the pass needs no clicks.
  final bool autoOpenDialog;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'T017 POC — version history',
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
      themeMode: dark ? ThemeMode.dark : ThemeMode.system,
      home: PocHomePage(mode: mode, autoOpenDialog: autoOpenDialog),
    );
  }
}

class PocHomePage extends StatefulWidget {
  const PocHomePage({
    super.key,
    required this.mode,
    this.autoOpenDialog = false,
  });

  final PocMode mode;
  final bool autoOpenDialog;

  @override
  State<PocHomePage> createState() => PocHomePageState();
}

class PocHomePageState extends State<PocHomePage> {
  List<PocVersion> _versions = pocSyntheticVersions();

  @override
  void initState() {
    super.initState();
    // dialog mode auto-opens the REAL dialog — no click needed so the
    // screenshot pass stays injection-free (runner-only flag).
    if (widget.mode == PocMode.dialog && widget.autoOpenDialog) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        showDialogForPoc(context, PocMode.row, truncated: false);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('T017 POC — version history')),
      body: Column(
        children: [
          const _PocNotice(),
          Expanded(
            child: Center(
              child: (widget.mode == PocMode.dialog)
                  ? const _DialogLauncher()
                  : Padding(
                      padding: const EdgeInsets.all(16),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 640),
                        child: Container(
                          decoration: BoxDecoration(
                            border: Border.all(
                              color: Theme.of(context).colorScheme.outline,
                            ),
                            borderRadius: BorderRadius.circular(16),
                          ),
                          child: ClipRRect(
                            borderRadius: BorderRadius.circular(16),
                            child: VersionHistoryContent(
                              mode: widget.mode,
                              versions: _versions,
                              onChanged: (next) =>
                                  setState(() => _versions = next),
                            ),
                          ),
                        ),
                      ),
                    ),
            ),
          ),
        ],
      ),
    );
  }
}

class _PocNotice extends StatelessWidget {
  const _PocNotice();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
      color: theme.colorScheme.tertiaryContainer,
      child: Text(
        'POC — synthetic data, no engine. Launch with: "row" (concept A: tap '
        'a row to expand), "panel" (concept B: info on the right hand section), '
        '"dialog" (real-dialog density check).',
        style: theme.textTheme.bodySmall,
      ),
    );
  }
}

class _DialogLauncher extends StatelessWidget {
  const _DialogLauncher();

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        FilledButton.icon(
          onPressed: () =>
              showDialogForPoc(context, PocMode.row, truncated: false),
          label: const Text('Open the real dialog (row mode)'),
        ),
        const SizedBox(height: 8),
        FilledButton.tonalIcon(
          onPressed: () =>
              showDialogForPoc(context, PocMode.panel, truncated: false),
          label: const Text('Open the real dialog (panel mode)'),
        ),
        const SizedBox(height: 8),
        FilledButton.tonalIcon(
          onPressed: () =>
              showDialogForPoc(context, PocMode.row, truncated: true),
          label: const Text('Open with truncated-walk banner'),
        ),
      ],
    );
  }
}

void showDialogForPoc(
  BuildContext context,
  PocMode mode, {
  required bool truncated,
}) {
  showDialog<void>(
    context: context,
    builder: (_) => VersionHistoryDialog(mode: mode, truncated: truncated),
  );
}

/// What the real app's `showVerbDialog` would wrap: constrained size so the
/// crammed-dialog density happens against a real Flutter dialog.
class VersionHistoryDialog extends StatelessWidget {
  const VersionHistoryDialog({
    super.key,
    required this.mode,
    this.truncated = false,
  });

  final PocMode mode;
  final bool truncated;

  @override
  Widget build(BuildContext context) {
    final size = MediaQuery.sizeOf(context);
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: mode == PocMode.panel ? 860 : 640,
          maxHeight: size.height * 0.85,
        ),
        child: Material(
          type: MaterialType.card,
          borderRadius: BorderRadius.circular(16),
          elevation: 8,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(16),
            child: _DialogHost(
              mode: mode,
              truncated: truncated,
              dialogContext: context,
            ),
          ),
        ),
      ),
    );
  }
}

/// In-dialog stateful host: verb mutations inside a real dialog land on
/// THIS list (the page-level host owns its own).
class _DialogHost extends StatefulWidget {
  const _DialogHost({
    required this.mode,
    required this.truncated,
    required this.dialogContext,
  });

  final PocMode mode;
  final bool truncated;
  final BuildContext dialogContext;

  @override
  State<_DialogHost> createState() => _DialogHostState();
}

class _DialogHostState extends State<_DialogHost> {
  List<PocVersion> _versions = pocSyntheticVersions();

  @override
  Widget build(BuildContext context) {
    return VersionHistoryContent(
      mode: widget.mode,
      versions: _versions,
      truncated: widget.truncated,
      dialogContext: widget.dialogContext,
      onChanged: (next) => setState(() => _versions = next),
    );
  }
}

/// Shared content: BOTH concepts render from this one widget tree; `mode`
/// switches the info placement only. The verbs + language are identical.
class VersionHistoryContent extends StatefulWidget {
  const VersionHistoryContent({
    super.key,
    required this.mode,
    required this.versions,
    this.truncated = false,
    this.dialogContext,
    required this.onChanged,
  });

  final PocMode mode;
  final List<PocVersion> versions;
  final bool truncated;

  /// Present when the content lives inside a showDialog — closing from the
  /// verb confirmations pops this, not the page.
  final BuildContext? dialogContext;

  final ValueChanged<List<PocVersion>> onChanged;

  @override
  State<VersionHistoryContent> createState() => VersionHistoryContentState();
}

class VersionHistoryContentState extends State<VersionHistoryContent> {
  String? openRowId; // row-expansion concept
  String? selectedId; // right-panel concept

  @override
  void initState() {
    super.initState();
    selectedId = widget.versions.isEmpty ? null : widget.versions.first.fileId;
  }

  @override
  void didUpdateWidget(VersionHistoryContent oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!widget.versions.any((v) => v.fileId == selectedId)) {
      selectedId = widget.versions.isEmpty
          ? null
          : widget.versions.first.fileId;
    }
    if (!widget.versions.any((v) => v.fileId == openRowId)) {
      openRowId = null;
    }
  }

  void toggleRow(String fileId) => setState(() {
    openRowId = openRowId == fileId ? null : fileId;
  });

  void selectVersion(String fileId) => setState(() => selectedId = fileId);

  PocVersion? get _head =>
      widget.versions.isEmpty ? null : widget.versions.first;

  void close() {
    final ctx = widget.dialogContext ?? context;
    Navigator.of(ctx).maybePop();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final versions = widget.versions;
    final bytes = versions.fold<BigInt>(
      BigInt.zero,
      (acc, v) => v.hidden ? acc : acc + v.sizeBytes,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 18, 12, 0),
          child: Row(
            children: [
              const Icon(Icons.history),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Version history — keynote-v2.pdf',
                      style: theme.textTheme.titleMedium,
                    ),
                    Text(
                      '${versions.length} versions · newest first · '
                      '${bytes.prettyBytes()} stored',
                      style: theme.textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
              IconButton(
                tooltip: 'Close',
                icon: const Icon(Icons.close),
                onPressed: close,
              ),
            ],
          ),
        ),
        if (widget.truncated)
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 10, 20, 0),
            child: TruncationBanner(count: versions.length),
          ),
        const Divider(height: 24),
        if (versions.isEmpty)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 48),
            child: Center(
              child: Text(
                '0 versions — this key is gone from the bucket '
                '(POC: the deletion landed)',
              ),
            ),
          )
        else if (widget.mode == PocMode.panel)
          Expanded(
            child: _PanelLayout(versions: versions, hostState: this),
          )
        else
          Expanded(
            child: ListView(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              children: [
                for (final v in versions)
                  RowExpansionCard(
                    version: v,
                    open: openRowId == v.fileId,
                    onToggle: () => setState(() {
                      openRowId = openRowId == v.fileId ? null : v.fileId;
                    }),
                    hostState: this,
                  ),
              ],
            ),
          ),
        const Divider(height: 24),
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
          child: PermDeleteFooter(
            versions: versions,
            hostState: this,
            theme: theme,
          ),
        ),
      ],
    );
  }
}

// ---------------------------------------------------------------------------
// Concept A — row-expansion (tap row → inline drop-down of info + verbs)
// ---------------------------------------------------------------------------

class RowExpansionCard extends StatelessWidget {
  const RowExpansionCard({
    super.key,
    required this.version,
    required this.open,
    required this.onToggle,
    required this.hostState,
  });

  final PocVersion version;
  final bool open;
  final VoidCallback onToggle;
  final VersionHistoryContentState hostState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final head = hostState._head;
    final isHead = head != null && version.fileId == head.fileId;
    return Card(
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        children: [
          InkWell(
            borderRadius: BorderRadius.circular(12),
            onTap: onToggle,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              child: Row(
                children: [
                  Icon(
                    version.hidden
                        ? Icons.visibility_off_outlined
                        : Icons.insert_drive_file_outlined,
                    size: 20,
                  ),
                  const SizedBox(width: 10),
                  Text(
                    fmtPocTime(version.uploadedAt),
                    style: theme.textTheme.bodyMedium?.copyWith(
                      decoration: version.hidden
                          ? TextDecoration.lineThrough
                          : null,
                    ),
                  ),
                  const SizedBox(width: 10),
                  Text(
                    version.sizeBytes.prettyBytes(),
                    style: theme.textTheme.bodySmall,
                  ),
                  const Spacer(),
                  if (isHead) const Pill(label: 'current', color: Colors.green),
                  if (version.hidden)
                    const Pill(label: 'hidden', color: Colors.orange),
                  Icon(open ? Icons.expand_less : Icons.expand_more, size: 20),
                ],
              ),
            ),
          ),
          if (open)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
              child: VersionInfoList(version: version, hostState: hostState),
            ),
        ],
      ),
    );
  }
}

// ---------------------------------------------------------------------------
// Concept B — master/detail (rows left, selected version's info right)
// ---------------------------------------------------------------------------

class _PanelLayout extends StatelessWidget {
  const _PanelLayout({required this.versions, required this.hostState});

  final List<PocVersion> versions;
  final VersionHistoryContentState hostState;

  @override
  Widget build(BuildContext context) {
    final head = hostState._head;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          flex: 5,
          child: ListView(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            children: [
              for (final v in versions)
                ListTile(
                  dense: true,
                  visualDensity: VisualDensity.compact,
                  selected: hostState.selectedId == v.fileId,
                  onTap: () => hostState.selectVersion(v.fileId),
                  title: Text(
                    fmtPocTime(v.uploadedAt),
                    style: TextStyle(
                      decoration: v.hidden ? TextDecoration.lineThrough : null,
                    ),
                  ),
                  subtitle: Text(v.sizeBytes.prettyBytes()),
                  trailing: (head != null && v.fileId == head.fileId)
                      ? const Pill(label: 'current', color: Colors.green)
                      : (v.hidden
                            ? const Pill(label: 'hidden', color: Colors.orange)
                            : null),
                ),
            ],
          ),
        ),
        const VerticalDivider(width: 1),
        Expanded(
          flex: 4,
          child: (hostState.selectedId == null)
              ? const Center(child: Text('Select a version'))
              : Padding(
                  padding: const EdgeInsets.all(12),
                  child: SingleChildScrollView(
                    child: VersionInfoList(
                      version: versions.firstWhere(
                        (v) => v.fileId == hostState.selectedId,
                      ),
                      hostState: hostState,
                    ),
                  ),
                ),
        ),
      ],
    );
  }
}

// ---------------------------------------------------------------------------
// Shared bits
// ---------------------------------------------------------------------------

class VersionInfoList extends StatelessWidget {
  const VersionInfoList({
    super.key,
    required this.version,
    required this.hostState,
  });

  final PocVersion version;
  final VersionHistoryContentState hostState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final head = hostState._head;
    final isHead = head != null && version.fileId == head.fileId;
    final alreadyCurrent = version.alreadyCurrent || isHead;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Version details', style: theme.textTheme.titleSmall),
        const SizedBox(height: 6),
        infoRow(theme, 'File id', version.fileId),
        infoRow(theme, 'Uploaded', fmtPocTime(version.uploadedAt)),
        infoRow(theme, 'Size', version.sizeBytes.prettyBytes()),
        infoRow(theme, 'Content sha1', version.sha1),
        if (alreadyCurrent)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Text(
              "This version's content is already the current content — "
              'restoring would add a byte-identical copy.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.outline,
              ),
            ),
          ),
        const SizedBox(height: 10),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            FilledButton.tonalIcon(
              onPressed: alreadyCurrent || version.hidden
                  ? null
                  : () => hostState.confirmRestore(context, version),
              icon: const Icon(Icons.restore),
              label: const Text('Restore this file version'),
            ),
            if (version.hidden)
              OutlinedButton.icon(
                onPressed: () => hostState.unhide(context, version),
                icon: const Icon(Icons.visibility_outlined),
                label: const Text('Remove hide marker'),
              ),
          ],
        ),
      ],
    );
  }

  Widget infoRow(ThemeData theme, String label, String value) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 108,
            child: Text(label, style: theme.textTheme.bodySmall),
          ),
          Expanded(
            child: SelectableText(value, style: theme.textTheme.bodySmall),
          ),
        ],
      ),
    );
  }
}

class TruncationBanner extends StatelessWidget {
  const TruncationBanner({super.key, required this.count});

  final int count;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: theme.colorScheme.errorContainer,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Text(
        'Showing the newest $count versions — this walk hit the page cap. '
        'Older versions exist but are not listed here.',
        style: theme.textTheme.bodySmall,
      ),
    );
  }
}

class PermDeleteFooter extends StatelessWidget {
  const PermDeleteFooter({
    super.key,
    required this.versions,
    required this.hostState,
    required this.theme,
  });

  final List<PocVersion> versions;
  final VersionHistoryContentState hostState;
  final ThemeData theme;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        OutlinedButton.icon(
          style: OutlinedButton.styleFrom(
            foregroundColor: theme.colorScheme.error,
            side: BorderSide(color: theme.colorScheme.error),
          ),
          onPressed: versions.isEmpty
              ? null
              : () => hostState.confirmPermDelete(context),
          icon: const Icon(Icons.delete_forever_outlined),
          label: const Text('Permanently delete all versions…'),
        ),
        const Spacer(),
        Flexible(
          child: Text(
            'browsing removes nothing — the verbs act on one version each',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.outline,
            ),
          ),
        ),
      ],
    );
  }
}

class Pill extends StatelessWidget {
  const Pill({super.key, required this.label, required this.color});

  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(
        border: Border.all(color: color),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Text(label, style: TextStyle(color: color, fontSize: 11)),
    );
  }
}

// ---------------------------------------------------------------------------
// Verb confirmations (the locked language laws, as dialogs)
// ---------------------------------------------------------------------------

extension PocVerbs on VersionHistoryContentState {
  void confirmRestore(BuildContext context, PocVersion version) {
    final head = _head;
    showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Restore this file version'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'Copies the ${fmtPocTime(version.uploadedAt)} version '
              "(${version.sizeBytes.prettyBytes()}) back in as a NEW "
              'version of keynote-v2.pdf.',
            ),
            const SizedBox(height: 8),
            if (head != null)
              Text(
                'The current version (${fmtPocTime(head.uploadedAt)}, '
                '${head.sizeBytes.prettyBytes()}) stays untouched — '
                'restoring never removes anything.',
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () {
              Navigator.pop(dialogContext);
              // Accumulation made visible: the copy lands as a new row.
              widget.onChanged([
                PocVersion(
                  fileId:
                      'poc_restored_${version.uploadedAt.millisecondsSinceEpoch}',
                  action: 'upload',
                  uploadedAt: DateTime.now(),
                  sizeBytes: version.sizeBytes,
                  sha1: version.sha1,
                ),
                ...widget.versions,
              ]);
            },
            child: const Text('Restore'),
          ),
        ],
      ),
    );
  }

  void unhide(BuildContext context, PocVersion version) {
    showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Remove hide marker'),
        content: const Text(
          'Removes the hide marker on this version — it becomes visible '
          'again. Nothing else on the file changes.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () {
              Navigator.pop(dialogContext);
              widget.onChanged([
                for (final v in widget.versions)
                  if (v.fileId == version.fileId)
                    PocVersion(
                      fileId: v.fileId,
                      action: 'upload',
                      uploadedAt: v.uploadedAt,
                      sizeBytes: v.sizeBytes,
                      sha1: v.sha1,
                    )
                  else
                    v,
              ]);
            },
            child: const Text('Remove hide marker'),
          ),
        ],
      ),
    );
  }

  void confirmPermDelete(BuildContext context) {
    final alive = widget.versions.where((v) => !v.hidden).length;
    final bytes = widget.versions.fold<BigInt>(
      BigInt.zero,
      (a, v) => v.hidden ? a : a + v.sizeBytes,
    );
    showDialog<void>(
      context: context,
      builder: (step1Context) => AlertDialog(
        title: const Text('Permanently delete…'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              '"keynote-v2.pdf"',
              style: TextStyle(fontWeight: FontWeight.bold),
            ),
            const SizedBox(height: 8),
            Text(
              '$alive versions will be destroyed, together with their '
              'entire history. Frees about ${bytes.prettyBytes()}.',
            ),
            const SizedBox(height: 8),
            const Text('Take a moment — this cannot be undone.'),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(step1Context),
            child: const Text('Cancel'),
          ),
          FilledButton.icon(
            style: FilledButton.styleFrom(
              backgroundColor: Theme.of(step1Context).colorScheme.error,
            ),
            onPressed: () {
              Navigator.pop(step1Context); // step 1 down…
              // The history dialog pops only when it IS a showDialog route
              // (real-dialog mode). Page-embedded POC content is not a route
              // and just stays put under step 2.
              if (widget.dialogContext != null) {
                Navigator.pop(widget.dialogContext!);
              }
              showDialog<void>(
                context: context,
                builder: (step2Context) => AlertDialog(
                  title: Text('Permanently delete all $alive versions'),
                  content: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text(
                        'Deletes every version of "keynote-v2.pdf" from B2 '
                        '— there is NO undo and NO copy survives.',
                      ),
                      const SizedBox(height: 6),
                      Text(
                        'Frees about ${bytes.prettyBytes()}.',
                        style: TextStyle(
                          color: Theme.of(step2Context).colorScheme.error,
                        ),
                      ),
                    ],
                  ),
                  actions: [
                    TextButton(
                      onPressed: () => Navigator.pop(step2Context),
                      child: const Text('Cancel'),
                    ),
                    FilledButton.icon(
                      style: FilledButton.styleFrom(
                        backgroundColor: Theme.of(
                          step2Context,
                        ).colorScheme.error,
                      ),
                      onPressed: () {
                        Navigator.pop(step2Context);
                        widget.onChanged(const []);
                      },
                      icon: const Icon(Icons.delete_forever_outlined),
                      label: Text('Permanently delete $alive versions'),
                    ),
                  ],
                ),
              );
            },
            icon: const Icon(Icons.arrow_forward),
            label: const Text('Review and confirm'),
          ),
        ],
      ),
    );
  }
}

String fmtPocTime(DateTime dt) {
  final mm = dt.month.toString().padLeft(2, '0');
  final dd = dt.day.toString().padLeft(2, '0');
  final hh = dt.hour.toString().padLeft(2, '0');
  final mi = dt.minute.toString().padLeft(2, '0');
  return '${dt.year}-$mm-$dd $hh:$mi';
}
