import 'package:flutter/material.dart';

import '../src/rust/api/browse_surface.dart' as browse;
import '../state/app_state.dart';
import '../util/format.dart';
import '../widgets/verb_dialogs.dart';
import '../widgets/verb_menu.dart';
import '../widgets/version_history.dart';

/// Storage browser: buckets on the left, the selected bucket's folder tree
/// on the right (T016 4a — breadcrumb drill-down riding T014's
/// cache-serve/freshness walk). Rows carry the floating verb Popover; the
/// row keeps its size, always.
class StoragePage extends StatelessWidget {
  const StoragePage({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppStateScope.of(context, listen: true);
    if (!state.isConnected) {
      return const _NotConnected();
    }
    return Padding(
      padding: const EdgeInsets.all(16),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final wide = constraints.maxWidth > 880;
          final buckets = _BucketPane(state: state);
          final files = FilesPane(state: state);
          if (wide) {
            return Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(width: 300, child: buckets),
                const VerticalDivider(),
                Expanded(child: files),
              ],
            );
          }
          return Column(
            children: [
              buckets,
              const Divider(),
              Expanded(child: files),
            ],
          );
        },
      ),
    );
  }
}

class _NotConnected extends StatelessWidget {
  const _NotConnected();

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.cloud_off_outlined, size: 48),
          const SizedBox(height: 12),
          const Text('Not connected — authorize on the Connection page first.'),
          const SizedBox(height: 12),
          FilledButton(
            onPressed: () => Navigator.of(context).popUntil((r) => r.isFirst),
            child: const Text('Go to Connection'),
          ),
        ],
      ),
    );
  }
}

class _BucketPane extends StatelessWidget {
  const _BucketPane({required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Text('Buckets', style: Theme.of(context).textTheme.titleMedium),
            const Spacer(),
            IconButton(
              tooltip: 'Refresh',
              onPressed: state.isConnected ? state.refreshBuckets : null,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        if (state.buckets.isEmpty)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 12),
            child: Text('(none visible)'),
          ),
        for (final bucket in state.buckets)
          ListTile(
            selected: bucket == state.selectedBucket,
            title: Text(bucket.bucketName),
            subtitle: Text('${bucket.bucketType} · ${bucket.bucketId}'),
            onTap: () => state.selectBucket(bucket),
          ),
      ],
    );
  }
}

/// Segments of the current prefix — `docs/photos/` renders as
/// `docs › photos` after the bucket chip. Tap a chip to drill to it.
List<String> _prefixSegments(String prefix) => prefix.isEmpty
    ? const []
    : prefix.split('/').where((s) => s.isNotEmpty).toList(growable: false);

/// Public for widget tests: the pane under the `isConnected` gate.
class FilesPane extends StatefulWidget {
  const FilesPane({super.key, required this.state});
  final AppState state;

  @override
  State<FilesPane> createState() => FilesPaneState();
}

class FilesPaneState extends State<FilesPane> {
  String? _hoveredKey;

  /// 4b: pick a verb, plan it in the dialog, route the plan to the state
  /// verb (the enqueue itself lives app-core-side; errors surface loud via
  /// [AppState.engineError], shown in the pane's banner).
  Future<void> _onRowMenu(
    BuildContext context,
    Offset rowGlobalOffset, {
    browse.FileEntryDto? file,
    String? folderName,
  }) async {
    final state = AppStateScope.of(context, listen: false);
    final bucket = state.selectedBucket;
    if (bucket == null) return;
    final verb = await showRowVerbMenu(
      context,
      rowGlobalOffset,
      isFolder: file == null,
    );
    if (verb == null || !context.mounted) return;
    if (verb == RowVerb.versionHistory && file != null) {
      await showVersionHistoryDialog(
        context,
        bucketName: bucket.bucketName,
        key: file.key,
        loader: () => state.listFileVersions(bucket.bucketId, file.key),
        ops: VersionHistoryOps(
          onRestore: (versionFileId) async =>
              await state.restoreVersion(
                bucketId: bucket.bucketId,
                key: file.key,
                versionFileId: versionFileId,
              ) !=
              null,
          onUnhide: () async {
            await state.unhideVersion(bucketId: bucket.bucketId, key: file.key);
            return state.engineError == null;
          },
          onDeleteKeyPermanently: () => state.deleteKeyPermanently(
            bucketId: bucket.bucketId,
            key: file.key,
          ),
        ),
      );
      return;
    }
    if (verb == RowVerb.deletePermanently && file != null) {
      // The shared two-step confirm needs the honest count + bytes — the
      // frozen-plan walk (T017 slice-3 law) IS that source.
      final listing = await state.listFileVersions(bucket.bucketId, file.key);
      if (!context.mounted || listing == null) return;
      final bytes = listing.rows
          .where((r) => !r.deleteMarker)
          .fold<BigInt>(BigInt.zero, (acc, r) => acc + r.contentLength);
      await showPermDeleteConfirm(
        context,
        key: listing.key,
        count: listing.rows.length,
        markers: listing.rows.where((r) => r.deleteMarker).length,
        bytes: bytes,
        onConfirm: () => state.deleteKeyPermanently(
          bucketId: bucket.bucketId,
          key: file.key,
        ),
      );
      return;
    }
    final kind = switch (verb) {
      RowVerb.copy => VerbKind.copy,
      RowVerb.move => VerbKind.move,
      RowVerb.rename => VerbKind.rename,
      _ => VerbKind.move,
    };
    final prefix = state.browsePrefix;
    final request = file != null
        ? VerbDialogRequest(
            kind: kind,
            isFolder: false,
            sourcePrefix: prefix,
            sourceName: file.displayName,
            sourceKey: file.key,
          )
        : VerbDialogRequest(
            kind: kind,
            isFolder: true,
            sourcePrefix: '$prefix$folderName/',
            sourceName: folderName!,
            subtreeKeys: state.files
                .map((f) => f.fileName)
                .where((key) => key.startsWith('$prefix$folderName/'))
                .toList(),
          );
    if (!context.mounted) return;
    final plan = await showVerbDialog(
      context,
      request,
      loader: state.listFolderQuiet,
      bucketName: bucket.bucketName,
    );
    if (plan == null || !context.mounted) return;
    final destPrefix = plan.destPrefix;
    switch ((kind, request.isFolder)) {
      case (VerbKind.copy, false):
        await state.enqueueCopyFile(
          bucketId: bucket.bucketId,
          fileId: file!.fileId,
          sourceFileName: file.key,
          destFileName: '$destPrefix${plan.destName}',
        );
      case (VerbKind.move, false):
        await state.enqueueMoveFile(
          bucketId: bucket.bucketId,
          fileId: file!.fileId,
          sourceFileName: file.key,
          destFileName: '$destPrefix${plan.destName}',
        );
      case (VerbKind.rename, false):
        await state.enqueueRenameFile(
          bucketId: bucket.bucketId,
          fileId: file!.fileId,
          sourceFileName: file.key,
          destFileName: '$destPrefix${plan.destName}',
        );
      case (VerbKind.move, true):
        await state.enqueueMoveDirectory(
          bucketId: bucket.bucketId,
          keyPrefix: request.sourcePrefix,
          newPrefix: '$destPrefix${plan.destName}/',
          renames: plan.renames,
        );
      case (VerbKind.copy, true):
        await state.enqueueCopyDirectory(
          bucketId: bucket.bucketId,
          keyPrefix: request.sourcePrefix,
          newPrefix: '$destPrefix${plan.destName}/',
          renames: plan.renames,
        );
      case (VerbKind.rename, true):
        // A folder rename is the move verb under a new prefix.
        await state.enqueueMoveDirectory(
          bucketId: bucket.bucketId,
          keyPrefix: request.sourcePrefix,
          newPrefix: '$destPrefix${plan.destName}/',
          renames: plan.renames,
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    // Listen on the scope, not the constructor field: the pane must
    // rebuild when browse state changes even if its parent skipped.
    final state = AppStateScope.of(context, listen: true);
    final bucket = state.selectedBucket;
    if (bucket == null) {
      return const Center(child: Text('Pick a bucket to browse.'));
    }
    final theme = Theme.of(context);
    final listing = state.browseListing;
    final segments = _prefixSegments(state.browsePrefix);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'Files in ${bucket.bucketName}',
                style: theme.textTheme.titleMedium,
              ),
            ),
            IconButton(
              tooltip: 'Refresh folder',
              onPressed: state.loadingFolder
                  ? null
                  : () => state.openFolder(
                      state.browsePrefix,
                      forceRefresh: true,
                    ),
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        // Breadcrumb chips: the bucket is always the first crumb; a tap
        // re-walks that prefix (T016 4a — navigation is the drill-down).
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 2,
            runSpacing: 4,
            children: [
              _crumb(
                context,
                bucket.bucketName,
                '',
                isCurrent: segments.isEmpty,
              ),
              for (var i = 0; i < segments.length; i++)
                _crumb(
                  context,
                  segments[i],
                  '${segments.take(i + 1).join('/')}/',
                  isCurrent: i == segments.length - 1,
                ),
            ],
          ),
        ),
        if (state.browseError != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Text(
              state.browseError!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        if (state.engineError != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Text(
              state.engineError!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        if (state.loadingFolder)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 8),
            child: SizedBox(
              width: 16,
              height: 16,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
          ),
        if (listing != null && listing.truncated)
          _TruncationBanner(prefix: listing.prefix),
        const Divider(),
        if (listing == null)
          const Expanded(child: Center(child: Text('Pick a folder to browse.')))
        else if (listing.folders.isEmpty && listing.files.isEmpty)
          const Expanded(child: Center(child: Text('(empty folder)')))
        else
          Expanded(
            child: ListView(
              children: [
                for (final folder in listing.folders)
                  _FolderRow(
                    key: ValueKey('folder:${listing.prefix}$folder'),
                    name: folder,
                    hovered: _hoveredKey == 'folder:$folder',
                    onHover: (h) => setState(
                      () => _hoveredKey = h ? 'folder:$folder' : null,
                    ),
                    onOpen: () => state.openFolder('${listing.prefix}$folder'),
                    onMenu: (context, offset) =>
                        _onRowMenu(context, offset, folderName: folder),
                  ),
                for (final f in listing.files)
                  _FileRow(
                    key: ValueKey('file:${f.key}'),
                    entry: f,
                    hovered: _hoveredKey == 'file:${f.key}',
                    onHover: (h) => setState(
                      () => _hoveredKey = h ? 'file:${f.key}' : null,
                    ),
                    onMenu: (context, offset) =>
                        _onRowMenu(context, offset, file: f),
                  ),
              ],
            ),
          ),
      ],
    );
  }

  Widget _crumb(
    BuildContext context,
    String label,
    String prefix, {
    required bool isCurrent,
  }) {
    final state = AppStateScope.of(context, listen: false);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        InkWell(
          onTap: state.loadingFolder ? null : () => state.openFolder(prefix),
          borderRadius: BorderRadius.circular(4),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
            child: Text(
              label,
              style: isCurrent
                  ? const TextStyle(fontWeight: FontWeight.w600)
                  : TextStyle(color: Theme.of(context).colorScheme.primary),
            ),
          ),
        ),
        if (!isCurrent) const Text('  ›  '),
      ],
    );
  }
}

/// T014 honesty law: a capped walk is a visible PREFIX of the real
/// listing — the UI says so, never passing truncation off as completeness.
class _TruncationBanner extends StatelessWidget {
  const _TruncationBanner({required this.prefix});
  final String prefix;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      margin: const EdgeInsets.symmetric(vertical: 6),
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(
        color: theme.colorScheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Text(
        'Listing $prefix is a truncated prefix of the real one — more keys '
        'exist than shown. Refresh to walk further.',
        style: theme.textTheme.bodySmall,
      ),
    );
  }
}

/// File row: name + size, the verb kebab floats on hover, right-click
/// opens the same menu. The row NEVER changes size for the menu (4a law).
class _FileRow extends StatelessWidget {
  const _FileRow({
    super.key,
    required this.entry,
    required this.hovered,
    required this.onHover,
    required this.onMenu,
  });

  final browse.FileEntryDto entry;
  final bool hovered;
  final void Function(bool) onHover;
  final void Function(BuildContext, Offset) onMenu;

  @override
  Widget build(BuildContext context) {
    final rowKey = 'file:${entry.key}';
    return MouseRegion(
      onEnter: (_) => onHover(true),
      onExit: (_) => onHover(false),
      child: GestureDetector(
        onSecondaryTapUp: (details) => onMenu(context, details.globalPosition),
        child: ListTile(
          dense: true,
          title: Text(entry.displayName, overflow: TextOverflow.ellipsis),
          subtitle: Text(
            '${entry.contentType} · ${entry.uploadTimestamp.prettyTimestampMs()}',
            overflow: TextOverflow.ellipsis,
          ),
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(entry.contentLength.prettyBytes()),
              _Kebab(
                visible: hovered,
                onTap: () {
                  final box = context.findRenderObject()! as RenderBox;
                  onMenu(context, box.localToGlobal(Offset.zero));
                },
                label: rowKey,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _FolderRow extends StatelessWidget {
  const _FolderRow({
    super.key,
    required this.name,
    required this.hovered,
    required this.onHover,
    required this.onOpen,
    required this.onMenu,
  });

  final String name;
  final bool hovered;
  final void Function(bool) onHover;
  final VoidCallback onOpen;
  final void Function(BuildContext, Offset) onMenu;

  @override
  Widget build(BuildContext context) {
    final rowKey = 'folder:$name';
    return MouseRegion(
      onEnter: (_) => onHover(true),
      onExit: (_) => onHover(false),
      child: GestureDetector(
        onSecondaryTapUp: (details) => onMenu(context, details.globalPosition),
        child: ListTile(
          dense: true,
          leading: const Icon(Icons.folder_outlined),
          title: Text(name, overflow: TextOverflow.ellipsis),
          onTap: onOpen,
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              _Kebab(
                visible: hovered,
                onTap: () {
                  final box = context.findRenderObject()! as RenderBox;
                  onMenu(context, box.localToGlobal(Offset.zero));
                },
                label: rowKey,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The kebab affordance: invisible (but space-holding) until hover, so the
/// row size never changes when the menu affordance appears.
class _Kebab extends StatelessWidget {
  const _Kebab({
    required this.visible,
    required this.onTap,
    required this.label,
  });

  final bool visible;
  final VoidCallback onTap;
  final String label;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      key: ValueKey('kebab:$label'),
      tooltip: 'Actions',
      // The row-verb Popover (T016 4a): floats over the list, row untouched.
      onPressed: onTap,
      visualDensity: VisualDensity.compact,
      splashRadius: 16,
      icon: Icon(
        Icons.more_vert,
        size: 18,
        color: visible
            ? Theme.of(context).colorScheme.onSurface
            : Colors.transparent,
      ),
    );
  }
}
