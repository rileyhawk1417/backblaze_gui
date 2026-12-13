import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../src/rust/api/browse_surface.dart' as browse;
import '../state/app_state.dart';
import '../state/deep_search.dart';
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

  // T018 s2 — one field, two honest tiers: editing filters THIS folder
  // (tier-1, with its scope note); Enter or the icon runs the cached
  // bucket-wide tier-2 search. Ctrl+F focuses the field.
  final TextEditingController _queryController = TextEditingController();
  final FocusNode _queryFocus = FocusNode();

  @override
  void dispose() {
    _queryController.dispose();
    _queryFocus.dispose();
    super.dispose();
  }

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
        onConfirm: () =>
            state.deleteKeyToTrash(bucketId: bucket.bucketId, key: file.key),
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
    final searching = state.cachedSearch != null;
    // Tier-1 (T018): while editing, the field narrows the current folder;
    // submitting escalates to the tier-2 cached bucket search. The
    // folder chain below always works off the FILTERED rows.
    final filter = searching ? '' : _queryController.text.toLowerCase();
    final filtering = !searching && filter.isNotEmpty && listing != null;
    final folders = listing == null
        ? const <String>[]
        : (filter.isEmpty
              ? listing.folders
              : listing.folders
                    .where(
                      (f) =>
                          '${listing.prefix}$f'.toLowerCase().contains(filter),
                    )
                    .toList(growable: false));
    final files = listing == null || filter.isEmpty
        ? (listing?.files ?? const [])
        : listing.files
              .where((f) => f.key.toLowerCase().contains(filter))
              .toList(growable: false);
    // New prefix → first page; also clamp when the walk shrinks under us.
    if (_pagePrefix != (listing?.prefix ?? state.browsePrefix)) {
      _pagePrefix = listing?.prefix ?? state.browsePrefix;
      _page = 0;
    }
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
        // T018 s2 — the search field (tier-1 filter live, tier-2 on
        // submit; Ctrl+F focuses). The icon button gives mouse users the
        // same escalation as Enter.
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.keyF, control: true):
                  _queryFocus.requestFocus,
              const SingleActivator(LogicalKeyboardKey.keyF, meta: true):
                  _queryFocus.requestFocus,
            },
            child: Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _queryController,
                    focusNode: _queryFocus,
                    decoration: InputDecoration(
                      isDense: true,
                      prefixIcon: const Icon(Icons.filter_alt, size: 18),
                      suffixIcon: ValueListenableBuilder<TextEditingValue>(
                        valueListenable: _queryController,
                        builder: (context, value, _) =>
                            (value.text.isNotEmpty || searching)
                            ? IconButton(
                                tooltip: 'Close results / clear filter',
                                icon: const Icon(Icons.close, size: 18),
                                onPressed: () => setState(() {
                                  _queryController.clear();
                                  state.clearSearch();
                                }),
                              )
                            : const SizedBox.shrink(),
                      ),
                      border: const OutlineInputBorder(),
                      hintText:
                          'Filter this folder · Enter searches the whole '
                          'bucket (cached)',
                    ),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (text) async {
                      final q = text.trim();
                      if (q.isEmpty) return;
                      await state.searchBucketCached(q);
                    },
                  ),
                ),
                const SizedBox(width: 6),
                ValueListenableBuilder<TextEditingValue>(
                  valueListenable: _queryController,
                  builder: (context, value, _) => IconButton(
                    tooltip: 'Search the whole bucket (cached)',
                    onPressed:
                        (value.text.trim().isEmpty || state.searchCachedLoading)
                        ? null
                        : () async {
                            await state.searchBucketCached(value.text.trim());
                          },
                    icon: const Icon(Icons.search),
                  ),
                ),
                if (state.searchCachedLoading)
                  const Padding(
                    padding: EdgeInsets.symmetric(horizontal: 8),
                    child: SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    ),
                  ),
              ],
            ),
          ),
        ),
        // Tier-1 honesty note: a filtered folder is never "the whole
        // bucket" — the note names its scope and the tier-2 escape.
        if (filtering)
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: Text(
              'Filtering this folder: ${files.length + folders.length} of '
              '${listing.files.length + listing.folders.length} rows '
              'match — this is NOT the whole bucket. Press Enter to search '
              'every cached name.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.outline,
              ),
            ),
          ),
        // Breadcrumb chips: the bucket is always the first crumb; a tap
        // re-walks that prefix (T016 4a — navigation is the drill-down).
        // Hidden while the results view is up — a crumb tap under results
        // would strand the search over the wrong context.
        if (!searching)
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
        if (!searching && state.browseError != null)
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
        if (listing != null && !searching && listing.truncated)
          _TruncationBanner(prefix: listing.prefix),
        const Divider(),
        // T018 s2: the results view replaces the folder chain entirely,
        // so its honesty lines can never be mistaken for folder rows.
        if (searching)
          Expanded(child: _SearchResults(state: state))
        else if (listing == null)
          const Expanded(child: Center(child: Text('Pick a folder to browse.')))
        else if (folders.isEmpty && files.isEmpty)
          Expanded(
            child: Center(
              child: Text(
                filtering
                    ? '(nothing in this folder matches "${_queryController.text.trim()}")'
                    : '(empty folder)',
              ),
            ),
          )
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

/// T018 s2 — tier-2 results view. Every line states its scope: searched
/// the LOCAL cache, its stamp age (or the never-listed case), declared
/// truncation, and the deep-search pointer for what the cache cannot
/// prove. This view never implies absence — an empty cache is not "no
/// such object" (tier-3 deep walk is the only absence proof).
class _SearchResults extends StatelessWidget {
  const _SearchResults({required this.state});
  final AppState state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final result = state.cachedSearch!;
    final hits = result.hits;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          'Cached results for “${result.query}”',
          style: theme.textTheme.titleMedium,
        ),
        const SizedBox(height: 2),
        Text(
          result.cacheAgeSecs == null
              ? 'This bucket hasn’t been listed yet, so empty here proves '
                    'nothing about what actually exists.'
              : 'Searched the local cache only — the bucket was last listed '
                    '${result.cacheAgeSecs}s ago.',
          style: theme.textTheme.bodySmall,
        ),
        if (result.truncated)
          Text(
            'Cut at the ${hits.length}-hit limit — more cached names match '
            'than shown.',
            style: theme.textTheme.bodySmall,
          ),
        if (state.searchError != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Text(
              state.searchError!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        // T018 s3-UI: the tier-3 walk's live strip — progress, cancel,
        // honest terminals — rendered only when a deep-search source is
        // wired at all (the pure-Dart seam today; the bridge later).
        if (state.deepSearchService != null) _DeepSearchSection(state: state),
        const SizedBox(height: 4),
        Expanded(
          child: hits.isEmpty
              ? Center(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        'No cached name contains “${result.query}”. This search '
                        'only sees what this app has walked before — try the '
                        'folders, or a deep search (T018 tier 3) to list the '
                        'whole bucket.',
                        textAlign: TextAlign.center,
                      ),
                      // The tier-3 launcher the sentence above promises:
                      // walk the whole bucket on B2 and prove presence —
                      // the only absence proof there is. Hidden while a
                      // walk runs (the strip owns that state) and in
                      // non-empty caches (stale-cache deep refresh is an
                      // s4 placement decision).
                      if (state.deepSearchPhase == DeepSearchPhase.idle ||
                          state.deepSearchPhase == DeepSearchPhase.cancelled ||
                          state.deepSearchPhase == DeepSearchPhase.failed)
                        Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: TextButton.icon(
                            onPressed: () => state.startDeepSearch(
                              state.selectedBucket!,
                              result.query,
                            ),
                            icon: const Icon(Icons.travel_explore, size: 18),
                            label: const Text(
                              'Deep search the whole bucket on B2',
                            ),
                          ),
                        ),
                    ],
                  ),
                )
              : ListView(
                  children: [
                    for (final h in hits)
                      ListTile(
                        dense: true,
                        title: Text(
                          h.displayName,
                          overflow: TextOverflow.ellipsis,
                        ),
                        subtitle: Text(
                          '${_folderOf(h.key)}  ·  ${h.contentLength.prettyBytes()}'
                          '  ·  ${h.uploadTimestamp.prettyTimestampMs()}',
                          overflow: TextOverflow.ellipsis,
                        ),
                        // Click-through to location: open the hit's folder
                        // (the ordinary cached walk), drop the results view.
                        onTap: () {
                          final i = h.key.lastIndexOf('/');
                          final prefix = i == -1
                              ? ''
                              : h.key.substring(0, i + 1);
                          state.clearSearch();
                          state.openFolder(prefix);
                        },
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

/// T018 s3-UI — the tier-3 walk's own strip inside the results card:
/// per-page progress (cumulative names read, matches so far), a Stop
/// button (truth still arrives as the service's Done event — this button
/// only asks), and the honest terminals: finished (with the page/match
/// ceilings declared when hit), cancelled (nothing committed), failed
/// (the service's message, verbatim). No indeterminate spinner — the
/// counters ARE the progress, and pumpAndSettle must settle.
class _DeepSearchSection extends StatelessWidget {
  const _DeepSearchSection({required this.state});

  final AppState state;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final done = state.deepSearchDone;
    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (state.deepSearchError != null)
            Text(
              state.deepSearchError!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          switch (state.deepSearchPhase) {
            DeepSearchPhase.idle => const SizedBox.shrink(),
            DeepSearchPhase.running => Row(
              children: [
                Expanded(
                  child: Text(
                    'Deep search running — page ${state.deepSearchPagesWalked}, '
                    '${state.deepSearchObjectsSeen} names read, '
                    '${state.deepSearchHits} matches so far.',
                  ),
                ),
                const SizedBox(width: 8),
                OutlinedButton.icon(
                  onPressed: state.cancelDeepSearch,
                  icon: const Icon(Icons.stop, size: 18),
                  label: const Text('Stop the walk'),
                ),
              ],
            ),
            DeepSearchPhase.complete => Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Deep search finished — ${done?.objectsSeen ?? BigInt.zero} names '
                  'read across ${done?.pagesWalked ?? 0} pages.',
                ),
                if (done?.pageCapped ?? false)
                  Text(
                    'The walk stopped at its page ceiling — keys beyond it '
                    'were never searched; everything shown is real, but '
                    'the bucket has more.',
                    style: theme.textTheme.bodySmall,
                  ),
                if (done?.hitsTruncated ?? false)
                  Text(
                    'More names matched than the cache holds — the walk '
                    'stopped at its match cap.',
                    style: theme.textTheme.bodySmall,
                  ),
              ],
            ),
            DeepSearchPhase.cancelled => Text(
              'Deep search cancelled at page ${done?.pagesWalked ?? 0} — '
              '${done?.objectsSeen ?? BigInt.zero} names read. Nothing was '
              'committed; the cache is untouched.',
            ),
            DeepSearchPhase.failed => Text(
              'Deep search failed — ${state.deepSearchError ?? 'unknown'}',
              style: TextStyle(color: theme.colorScheme.error),
            ),
          },
        ],
      ),
    );
  }
}

String _folderOf(String key) {
  final i = key.lastIndexOf('/');
  return i == -1 ? 'bucket root' : key.substring(0, i + 1);
}
