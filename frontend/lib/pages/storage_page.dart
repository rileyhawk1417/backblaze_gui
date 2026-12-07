import 'package:flutter/material.dart';

import '../src/rust/api/browse_surface.dart' as browse;
import '../state/app_state.dart';
import '../util/format.dart';
import '../widgets/download_dialogs.dart';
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

/// T014 s2 pagination law: rows per page; page controls appear once a
/// folder's file count exceeds this.
const int kBrowsePageSize = 200;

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

  // T014 s2 pagination law state — see _PageBar. Reset on prefix change.
  int _page = 0;
  String? _pagePrefix;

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
      // T028 s4 delete-verb swap: the observed trash rule on THIS bucket
      // decides whether "Move to trash…" is the default delete verb.
      recycleOn: state.recycleDaysOf(bucket.bucketId) != null,
    );
    if (verb == null || !context.mounted) return;
    if (verb == RowVerb.downloadDirectory && file == null) {
      // T029 s3 — the planned directory download: preview the cached
      // subtree rust-side first (same walk the enqueue uses), then open
      // the per-child decision dialog. Engine errors surface loud in the
      // pane's banner; the dialog handles the empty-cache case itself.
      final preview = await state.previewDownloadDirectory(
        bucketId: bucket.bucketId,
        keyPrefix: '${state.browsePrefix}$folderName/',
      );
      if (!context.mounted) return;
      if (preview == null) return;
      await showDirectoryDownloadConfirm(
        context,
        state: state,
        bucketId: bucket.bucketId,
        bucketName: bucket.bucketName,
        keyPrefix: '${state.browsePrefix}$folderName/',
        folderName: folderName!,
        preview: preview,
      );
      return;
    }
    if (verb == RowVerb.download && file != null) {
      // T029 s2 — the enqueue-time gate dialog: destination + per-download
      // override, then a frozen plan into state.enqueueDownload. The row
      // already carries the truth the gate needs (id, listing sha1).
      await showDownloadConfirm(
        context,
        state: state,
        bucketId: bucket.bucketId,
        bucketName: bucket.bucketName,
        remoteKey: file.key,
        fileId: file.fileId,
        fileName: file.displayName,
        bytes: file.contentLength,
        expectedSha1: file.contentSha1,
      );
      return;
    }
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
    if (verb == RowVerb.moveToTrash && file != null) {
      // T028 s4 — recycle delete: the head's bytes back first, the purge
      // date as ≈ (trashed now + the 8-day window), then the two-step
      // (typed key) confirm. The engine verb is the ONE TrashMove job.
      final listing = await state.listFileVersions(bucket.bucketId, file.key);
      if (!context.mounted || listing == null) return;
      final headBytes = listing.rows
          .where((r) => !r.deleteMarker)
          .fold<BigInt>(BigInt.zero, (acc, r) => acc + r.contentLength);
      await showMoveToTrashConfirm(
        context,
        key: file.key,
        bytes: headBytes,
        purgeAt: trashPurgeDateTime(
          BigInt.from(DateTime.now().millisecondsSinceEpoch),
        ),
        onConfirm: () => state.deleteKeyToTrash(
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
    // New prefix → first page; also clamp when the walk shrinks under us.
    if (_pagePrefix != (listing?.prefix ?? state.browsePrefix)) {
      _pagePrefix = listing?.prefix ?? state.browsePrefix;
      _page = 0;
    }
    final files = listing?.files ?? const [];
    final pages = (files.length + kBrowsePageSize - 1) ~/ kBrowsePageSize;
    if (_page >= pages) _page = pages > 0 ? pages - 1 : 0;
    final pageFiles = files
        .skip(_page * kBrowsePageSize)
        .take(kBrowsePageSize)
        .toList(growable: false);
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
            child: Column(
              children: [
                Expanded(
                  child: ListView(
                    children: [
                      // Folders stay pinned to page 1 — drill-down rows are
                      // navigation, not entries to page through.
                      if (_page == 0)
                        for (final folder in listing.folders)
                          _FolderRow(
                            key: ValueKey('folder:${listing.prefix}$folder'),
                            name: folder,
                            hovered: _hoveredKey == 'folder:$folder',
                            onHover: (h) => setState(
                              () => _hoveredKey = h ? 'folder:$folder' : null,
                            ),
                            onOpen: () =>
                                state.openFolder('${listing.prefix}$folder'),
                            onMenu: (context, offset) =>
                                _onRowMenu(context, offset, folderName: folder),
                          ),
                      for (final f in pageFiles)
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
                if (pages > 1)
                  _PageBar(
                    page: _page,
                    pages: pages,
                    total: files.length,
                    pageSize: kBrowsePageSize,
                    onFirst: () => setState(() => _page = 0),
                    onPrev: () => setState(() => _page -= 1),
                    onNext: () => setState(() => _page += 1),
                    onLast: () => setState(() => _page = pages - 1),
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
    final theme = Theme.of(context);
    return MouseRegion(
      onEnter: (_) => onHover(true),
      onExit: (_) => onHover(false),
      child: GestureDetector(
        onSecondaryTapUp: (details) => onMenu(context, details.globalPosition),
        child: ListTile(
          dense: true,
          // T014 s2 row law: ONE line — name · size chip · date. No subtitle.
          title: Row(
            children: [
              Expanded(
                child: Text(entry.displayName, overflow: TextOverflow.ellipsis),
              ),
              const SizedBox(width: 8),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                decoration: BoxDecoration(
                  color: theme.colorScheme.secondaryContainer,
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Text(
                  entry.contentLength.prettyBytes(),
                  style: theme.textTheme.labelSmall,
                ),
              ),
              const SizedBox(width: 8),
              Text(
                entry.uploadTimestamp.prettyTimestampMs(),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.outline,
                ),
              ),
            ],
          ),
          trailing: _Kebab(
            visible: hovered,
            onTap: () {
              final box = context.findRenderObject()! as RenderBox;
              onMenu(context, box.localToGlobal(Offset.zero));
            },
            label: rowKey,
          ),
        ),
      ),
    );
  }
}

// T014 s2 pagination law: explicit page controls under the file rows.
class _PageBar extends StatelessWidget {
  const _PageBar({
    required this.page,
    required this.pages,
    required this.total,
    required this.pageSize,
    required this.onFirst,
    required this.onPrev,
    required this.onNext,
    required this.onLast,
  });

  final int page;
  final int pages;
  final int total;
  final int pageSize;
  final VoidCallback onFirst;
  final VoidCallback onPrev;
  final VoidCallback onNext;
  final VoidCallback onLast;

  @override
  Widget build(BuildContext context) {
    final from = page * pageSize + 1;
    final to = (page + 1) * pageSize > total ? total : (page + 1) * pageSize;
    return Row(
      children: [
        IconButton(
          tooltip: 'First page',
          onPressed: page > 0 ? onFirst : null,
          icon: const Icon(Icons.first_page),
        ),
        IconButton(
          tooltip: 'Previous page',
          onPressed: page > 0 ? onPrev : null,
          icon: const Icon(Icons.navigate_before),
        ),
        Expanded(
          child: Text(
            'Files page ${page + 1} of $pages — ${_comma(from)}–${_comma(to)} '
            'of ${_comma(total)}',
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        IconButton(
          tooltip: 'Next page',
          onPressed: page < pages - 1 ? onNext : null,
          icon: const Icon(Icons.navigate_next),
        ),
        IconButton(
          tooltip: 'Last page',
          onPressed: page < pages - 1 ? onLast : null,
          icon: const Icon(Icons.last_page),
        ),
      ],
    );
  }
}

String _comma(int n) {
  final digits = n.toString();
  final out = StringBuffer();
  for (var i = 0; i < digits.length; i++) {
    final left = digits.length - i;
    if (i > 0 && left % 3 == 0) out.write(',');
    out.write(digits[i]);
  }
  return out.toString();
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
