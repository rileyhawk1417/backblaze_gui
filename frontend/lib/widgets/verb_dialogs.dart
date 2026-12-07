import 'package:flutter/material.dart';

import '../src/rust/api/browse_surface.dart' as browse;
import '../util/format.dart';

/// T016 4b — the copy/move/rename dialog family.
///
/// ONE informative dialog serves copy AND move AND rename (the locked
/// design; no two-step, no typed confirm — the destructive T013 tier stays
/// reserved for whole-connection forget). Copy carries the same collision
/// options minus the amber block: a same-name copy is an extra version,
/// and nothing is modified at the source. Move/rename get the amber card,
/// the source-removal sentence, and the honest-race footnote. Rename adds
/// "the old name keeps its version history".
///
/// Same-bucket only: cross-bucket is an engine fact (the CopyMove spec
/// carries one bucket), so the destination composer never leaves it.

enum VerbKind { copy, move, rename }

/// Everything the dialog needs to plan one verb.
class VerbDialogRequest {
  VerbDialogRequest({
    required this.kind,
    required this.isFolder,
    required this.sourcePrefix,
    required this.sourceName,
    this.sourceKey,
    this.subtreeKeys = const [],
  });

  final VerbKind kind;
  final bool isFolder;

  /// For files: the browse prefix the row lives in ('' at the root).
  /// For folders: the folder's OWN prefix with trailing '/'.
  final String sourcePrefix;

  /// File leaf name, or the folder name without the slash.
  final String sourceName;

  /// The file's full key (null for folders).
  final String? sourceKey;

  /// Folder verbs only: every file key the state knows under the folder
  /// (the flat names listing — the same cache the engine plans from).
  final List<String> subtreeKeys;
}

/// A confirmed plan — the caller routes it to the matching AppState verb.
class VerbPlan {
  const VerbPlan({
    required this.kind,
    required this.isFolder,
    required this.destPrefix,
    required this.destName,
    this.renames = const {},
    this.collidedDestKeys = const [],
  });

  final VerbKind kind;
  final bool isFolder;

  /// Destination prefix with trailing '/'.
  final String destPrefix;

  /// File copy/move: the kept or auto-renamed leaf. Rename: the new leaf.
  /// Folder verbs: the folder's target name (no slash).
  final String destName;

  /// Folder ops only: rel path under the source → minted leaf.
  final Map<String, String> renames;

  /// Destination keys that already existed at check time (honesty carry).
  final List<String> collidedDestKeys;
}

/// Opens the dialog. [loader] preflights listings (quiet — it never
/// mutates the browse state); the page binds `state.listFolderQuiet`.
Future<VerbPlan?> showVerbDialog(
  BuildContext context,
  VerbDialogRequest request, {
  required Future<browse.FolderListingDto?> Function(String prefix) loader,
  required String bucketName,
}) {
  return showDialog<VerbPlan>(
    context: context,
    builder: (_) =>
        VerbDialog(request: request, loader: loader, bucketName: bucketName),
  );
}

class VerbDialog extends StatefulWidget {
  const VerbDialog({
    super.key,
    required this.request,
    required this.loader,
    required this.bucketName,
  });

  final VerbDialogRequest request;
  final Future<browse.FolderListingDto?> Function(String prefix) loader;
  final String bucketName;

  @override
  State<VerbDialog> createState() => _VerbDialogState();
}

class _VerbDialogState extends State<VerbDialog> {
  VerbKind get kind => widget.request.kind;
  bool get isFolder => widget.request.isFolder;
  bool get isCopy => kind == VerbKind.copy;

  /// Destination path segments (under the fixed bucket chip).
  final List<String> _destSegments = [];

  /// Final leaf: editable for rename (file) and folder targets; derived
  /// for plain file copy/move.
  late final TextEditingController _nameField = TextEditingController(
    text: (kind == VerbKind.rename || isFolder)
        ? widget.request.sourceName
        : '',
  );

  /// Immediate subfolder suggestions of the current dest prefix.
  List<String> _destFolders = [];
  List<String> _destFileKeys = [];
  String? _destError;
  bool _walkingDest = false;

  bool _autoRename = true;
  bool _pickAnother = false;

  @override
  void initState() {
    super.initState();
    _walkDest('');
  }

  @override
  void dispose() {
    _nameField.dispose();
    super.dispose();
  }

  String get _destPrefix {
    if (_destSegments.isEmpty) return '';
    return '${_destSegments.join('/')}/';
  }

  /// Where the folder's children land.
  String get _folderTargetPrefix => '$_destPrefix${_nameField.text.trim()}/';

  /// Rel paths (under the folder prefix) of every known child.
  List<String> get _childRels => widget.request.subtreeKeys.map((key) {
    return key.startsWith(widget.request.sourcePrefix)
        ? key.substring(widget.request.sourcePrefix.length)
        : key;
  }).toList();

  List<String> get _childDestKeys =>
      _childRels.map((rel) => '$_folderTargetPrefix$rel').toList();

  List<String> get _collidedChildKeys =>
      _childDestKeys.where(_collidesAtDest).toList();

  bool _collidesAtDest(String key) => _destFileKeys.contains(key);

  /// The file's own-name destination key (before any auto-rename) — for
  /// a rename that is the TYPED name.
  String get _fileOwnNameKey =>
      '$_destPrefix'
      '${kind == VerbKind.rename ? _nameField.text.trim() : widget.request.sourceName}';

  /// The file's final leaf: rename uses the typed name; plain copy/move
  /// keep the name — or the auto-renamed one when it collides and the
  /// toggle is on (off = keep the name; landing just adds a version).
  String get _fileDestLeaf {
    if (kind == VerbKind.rename) return _nameField.text.trim();
    final collides = _collidesAtDest(_fileOwnNameKey);
    return collides && _autoRename
        ? _mintLeaf(_destPrefix, widget.request.sourceName)
        : widget.request.sourceName;
  }

  String get _fileDestKey => '$_destPrefix$_fileDestLeaf';

  /// `name (1).ext`, counting up until the dest is free of both the dest
  /// listing and everything minted this session (facade/UI concern — if
  /// it collides by landing time it still just accumulates a version).
  String _mintLeaf(String destPrefix, String leaf) {
    final dot = leaf.lastIndexOf('.');
    final base = dot <= 0 ? leaf : leaf.substring(0, dot);
    final ext = dot <= 0 ? '' : leaf.substring(dot);
    for (var n = 1; ; n++) {
      final candidate = '$base ($n)$ext';
      if (!_collidesAtDest('$destPrefix$candidate')) return candidate;
    }
  }

  static String _leafOf(String keyOrRel) {
    final slash = keyOrRel.lastIndexOf('/');
    return slash < 0 ? keyOrRel : keyOrRel.substring(slash + 1);
  }

  Future<void> _walkDest(String prefix) async {
    setState(() {
      _walkingDest = true;
      _destError = null;
      _pickAnother = false;
    });
    try {
      final listing = await widget.loader(prefix);
      if (!mounted) return;
      if (listing == null) {
        setState(() {
          _walkingDest = false;
          _destError = 'not connected — reconnect first';
        });
        return;
      }
      // Trust the walk's normalization: the listing names what it walked.
      final shown = listing.prefix;
      final segments = shown.isEmpty
          ? <String>[]
          : (shown.endsWith('/') ? shown.substring(0, shown.length - 1) : shown)
                .split('/');
      setState(() {
        _destSegments
          ..clear()
          ..addAll(segments);
        _destFolders = listing.folders;
        _destFileKeys = listing.files.map((f) => f.key).toList();
        _walkingDest = false;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _walkingDest = false;
        _destError = e.toString();
      });
    }
  }

  bool get _planReady {
    if (_walkingDest || _destError != null) return false;
    if (kind == VerbKind.rename && _nameField.text.trim().isEmpty) return false;
    if (isFolder) {
      if (_nameField.text.trim().isEmpty) return false;
      if (_childRels.isEmpty) return false; // nothing cached to fan out
    }
    return true;
  }

  VerbPlan _buildPlan() {
    if (isFolder) {
      return VerbPlan(
        kind: kind,
        isFolder: true,
        destPrefix: _destPrefix,
        destName: _nameField.text.trim(),
        renames: _renamesMap,
        collidedDestKeys: _collidedChildKeys,
      );
    }
    final collision = _collidesAtDest(_fileOwnNameKey);
    return VerbPlan(
      kind: kind,
      isFolder: false,
      destPrefix: _destPrefix,
      destName: _fileDestLeaf,
      collidedDestKeys: collision ? [_fileOwnNameKey] : const [],
    );
  }

  Map<String, String> get _renamesMap {
    if (!_autoRename) return const {};
    final map = <String, String>{};
    for (final rel in _childRels) {
      if (_collidesAtDest('$_folderTargetPrefix$rel')) {
        map[rel] = _mintLeaf(_folderTargetPrefix, _leafOf(rel));
      }
    }
    return map;
  }

  /// The file's own-name destination key exists at the destination?
  bool get _fileCollides => _collidesAtDest(_fileOwnNameKey);

  String get _title {
    final what = isFolder
        ? '${widget.request.sourceName}/'
        : widget.request.sourceName;
    switch (kind) {
      case VerbKind.copy:
        return 'Copy $what to $_destPrefix';
      case VerbKind.move:
        return 'Move $what to $_destPrefix';
      case VerbKind.rename:
        return 'Rename $what';
    }
  }

  List<TextSpan> _whatHappens() {
    TextSpan bold(String s) => TextSpan(
      text: s,
      style: const TextStyle(fontWeight: FontWeight.w600),
    );
    final name = widget.request.sourceName;
    final destKey = isFolder
        ? '${_folderTargetPrefix.substring(0, _folderTargetPrefix.length - 1)}/'
        : _fileDestKey;
    switch (kind) {
      case VerbKind.copy:
        return isFolder
            ? [
                const TextSpan(text: 'Copy '),
                bold('$name/'),
                TextSpan(text: ' (${_childRels.length} files) to '),
                bold(destKey),
                const TextSpan(
                  text:
                      ': each file is copied; the source folder is untouched.',
                ),
              ]
            : [
                const TextSpan(text: 'A new version of '),
                bold(name),
                const TextSpan(text: ' is created at '),
                bold(destKey),
                const TextSpan(text: '. Nothing is modified at the source.'),
              ];
      case VerbKind.move:
        return isFolder
            ? [
                const TextSpan(text: 'Move '),
                bold('$name/'),
                TextSpan(text: ' (${_childRels.length} files) to '),
                bold(destKey),
                const TextSpan(
                  text:
                      ': each file is copied, then removed under its old '
                      'name. Older versions of the source names stay in '
                      'their version lists.',
                ),
              ]
            : [
                TextSpan(text: '$name is copied to '),
                bold(destKey),
                TextSpan(
                  text:
                      ', then the current version under '
                      '${widget.request.sourcePrefix.isEmpty ? 'the bucket root' : widget.request.sourcePrefix} '
                      'is removed; older versions of the source name stay '
                      'in its version list.',
                ),
              ];
      case VerbKind.rename:
        return isFolder
            ? [
                const TextSpan(text: 'The folder becomes '),
                bold(destKey),
                const TextSpan(
                  text:
                      ': every file is copied under the new name, then '
                      'removed from the old one. Older versions of the '
                      'source names stay in their version lists.',
                ),
              ]
            : [
                const TextSpan(text: 'The file is renamed to '),
                bold(destKey),
                const TextSpan(
                  text: '; the old name keeps its version history.',
                ),
              ];
    }
  }

  String get _confirmLabel {
    switch (kind) {
      case VerbKind.copy:
        return isFolder
            ? 'Copy folder (${_childRels.length} files)'
            : 'Copy file';
      case VerbKind.move:
        return isFolder
            ? 'Move folder (${_childRels.length} files)'
            : 'Move file';
      case VerbKind.rename:
        return isFolder ? 'Rename folder' : 'Rename file';
    }
  }

  bool get _verbCollides =>
      isFolder ? _collidedChildKeys.isNotEmpty : _fileCollides;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AlertDialog(
      title: Text(
        _title,
        style: theme.textTheme.titleMedium,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      content: SizedBox(
        width: 480,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text.rich(
                TextSpan(children: _whatHappens()),
                style: theme.textTheme.bodyMedium?.copyWith(height: 1.35),
              ),
              if (kind == VerbKind.move) ...[
                const SizedBox(height: 8),
                Text(
                  'If a file appears at the destination after this check, the '
                  'move becomes an extra version there — nothing is '
                  'overwritten either way.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.outline,
                  ),
                ),
              ],
              const SizedBox(height: 12),
              _buildDestination(theme),
              const SizedBox(height: 12),
              if (isFolder && _childRels.isEmpty)
                Text(
                  'Nothing is cached under ${widget.request.sourceName}/ yet — '
                  'browse the folder first, then retry.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              if (_verbCollides) ...[
                const SizedBox(height: 12),
                _buildCollisionCard(theme),
              ],
              if (_destError != null) ...[
                const SizedBox(height: 8),
                Text(
                  _destError!,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              ],
              if (_walkingDest)
                const Padding(
                  padding: EdgeInsets.only(top: 4),
                  child: Text('reading the destination…'),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const Key('verb-confirm'),
          onPressed: _planReady
              ? () => Navigator.of(context).pop(_buildPlan())
              : null,
          child: Text(_confirmLabel),
        ),
      ],
    );
  }

  Widget _buildCollisionCard(ThemeData theme) {
    final names = isFolder
        ? _collidedChildKeys.map(_leafOf).toList()
        : [
            kind == VerbKind.rename
                ? _nameField.text.trim()
                : widget.request.sourceName,
          ];
    final showNames = names.take(6);
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: isCopy
            ? theme.colorScheme.surfaceContainerHighest
            : theme.colorScheme.errorContainer.withValues(alpha: 0.35),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: isCopy
              ? theme.colorScheme.outlineVariant
              : theme.colorScheme.error.withValues(alpha: 0.4),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            isFolder
                ? '${names.length} of ${_childRels.length} files already exist at the destination:'
                : 'A file with this name already exists at the destination:',
            style: theme.textTheme.titleSmall,
          ),
          const SizedBox(height: 4),
          ...showNames.map(
            (n) => Text('  •  $n', style: theme.textTheme.bodySmall),
          ),
          if (names.length > 6)
            Text(
              '  … and ${names.length - 6} more',
              style: theme.textTheme.bodySmall,
            ),
          const SizedBox(height: 8),
          Row(
            children: [
              Switch(
                key: const Key('verb-auto-rename'),
                value: _autoRename,
                onChanged: (v) => setState(() => _autoRename = v),
              ),
              const SizedBox(width: 6),
              Expanded(child: autoRenameNote(theme)),
            ],
          ),
          Align(
            alignment: Alignment.centerRight,
            child: TextButton(
              key: const Key('verb-pick-another'),
              onPressed: () => setState(() => _pickAnother = true),
              child: const Text('Pick another folder…'),
            ),
          ),
          if (_pickAnother)
            Text(
              'Choose a different branch above — everything you set so far is kept.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.outline,
              ),
            ),
        ],
      ),
    );
  }

  Widget autoRenameNote(ThemeData theme) {
    final String? mintedFirst;
    if (!_autoRename) {
      mintedFirst = null;
    } else if (isFolder) {
      mintedFirst = _renamesMap.keys.isEmpty ? null : _renamesMap.keys.first;
    } else {
      mintedFirst = _fileCollides ? _fileDestLeaf : null;
    }
    final subtitle = isCopy
        ? 'the copy adds another version; nothing is overwritten'
        : 'an extra version accumulates; nothing is overwritten';
    return Text.rich(
      TextSpan(
        text: mintedFirst == null
            ? 'Keep the same name — $subtitle'
            : 'Auto-rename to "$mintedFirst" — $subtitle',
        style: theme.textTheme.bodySmall,
      ),
    );
  }

  Widget _buildDestination(ThemeData theme) {
    final crumbs = <Widget>[
      Padding(
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
        child: InkWell(
          key: const Key('dest-crumb:root'),
          onTap: () => _walkDest(''),
          borderRadius: BorderRadius.circular(6),
          child: Text(
            '${widget.bucketName} ›',
            style: theme.textTheme.bodyMedium?.copyWith(
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ),
      for (var i = 0; i < _destSegments.length; i++)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
          child: InkWell(
            key: Key('dest-crumb:$i'),
            onTap: () =>
                _walkDest('${_destSegments.sublist(0, i + 1).join('/')}/'),
            borderRadius: BorderRadius.circular(6),
            child: Text(
              '${_destSegments[i]}/ ›',
              style: theme.textTheme.bodyMedium?.copyWith(
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          kind == VerbKind.rename
              ? 'New location'
              : 'Destination (inside this bucket)',
          style: theme.textTheme.titleSmall,
        ),
        Wrap(children: crumbs),
        if (_destFolders.isNotEmpty)
          Wrap(
            spacing: 6,
            children: _destFolders
                .map(
                  (f) => ActionChip(
                    key: Key('dest-sub:${f.substring(0, f.length - 1)}'),
                    label: Text(f),
                    onPressed: () => _walkDest('$_destPrefix$f'),
                  ),
                )
                .toList(),
          ),
        const SizedBox(height: 6),
        TextField(
          key: const Key('verb-dest-name'),
          controller: _nameField,
          enabled: kind == VerbKind.rename || isFolder,
          decoration: InputDecoration(
            isDense: true,
            border: const OutlineInputBorder(),
            labelText: isFolder
                ? 'Folder keeps this name'
                : kind == VerbKind.rename
                ? 'New file name'
                : 'File name at the destination',
            helperText: isFolder
                ? 'Typing a new name moves it into a new folder of that name'
                : null,
          ),
          onChanged: (_) => setState(() {}),
        ),
      ],
    );
  }
}

// ===== T028 slice 4 — the recycle-bin dialog family =====
//
// Recycle verbs reuse the locked T016/T017 dialog laws:
// - destructive tier (move-to-trash, empty-trash) → two-step confirm, and
//   the T013 tier (typed word) where the thing dying is a whole
//   bucket's trash or the original's history;
// - copy tier (restore-from-trash) → single informative confirm, amber
//   cards for honest trade-offs, never a silent gate either way.

/// The typed confirmation word — the T013 step-2 law generalized. The
/// button stays disabled until the typed text matches exactly; only then
/// does [onConfirm] fire through the single state verb.
Future<void> showTypedWordConfirm(
  BuildContext context, {
  required String title,
  required String requiredWord,
  required String wordKind,
  required List<String> sentences,
  required VoidCallback onConfirm,
  bool danger = true,
}) {
  return showDialog<void>(
    context: context,
    builder: (dialogContext) {
      final controller = TextEditingController();
      return StatefulBuilder(
        builder: (context, setState) {
          final matches = controller.text == requiredWord;
          final theme = Theme.of(context);
          return AlertDialog(
            title: Text(title),
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                for (final sentence in sentences) Text(sentence),
                TextField(
                  controller: controller,
                  autofocus: true,
                  onChanged: (_) => setState(() {}),
                  decoration: const InputDecoration(
                    border: OutlineInputBorder(),
                  ),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const Text('Cancel'),
              ),
              FilledButton(
                style: danger
                    ? FilledButton.styleFrom(
                        backgroundColor: theme.colorScheme.error,
                      )
                    : null,
                onPressed: matches
                    ? () {
                        Navigator.pop(dialogContext);
                        onConfirm();
                      }
                    : null,
                child: const Text('Confirm'),
              ),
            ],
          );
        },
      );
    },
  );
}

/// Move-to-trash confirm — the delete-verb swap (T028 s4). Two steps:
/// step 1 carries the honest trade-offs (the original's version history
/// ends at entry — the recycle bin IS version management; a full copy
/// parks until ≈ the purge date; storage doubles while parked), step 2 is
/// the typed word (the key) — the copy parks a RESTORABLE file but the
/// original stack itself is destroyed.
Future<void> showMoveToTrashConfirm(
  BuildContext context, {
  required String key,
  required BigInt bytes,
  required DateTime purgeAt,
  required VoidCallback onConfirm,
}) {
  final relative = relativePurgeWindow(purgeAt);
  return showDialog<void>(
    context: context,
    builder: (step1Context) => AlertDialog(
      title: const Text('Move to trash…'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('"$key"', style: const TextStyle(fontWeight: FontWeight.bold)),
          const SizedBox(height: 8),
          Text(
            'Moves to the bucket\u2019s trash: a full copy '
            '(${bytes.prettyBytes()} — copies park whole) goes under '
            '"trash/$key" until it '
            'purges ≈ $relative (server-side timing, ≈ not '
            'guaranteed). Storage doubles while the copy is parked.',
          ),
          const SizedBox(height: 8),
          const Text(
            'The original (with its whole version history) is removed when '
            'the job runs.',
          ),
          const SizedBox(height: 8),
          const Text('Trash restores are free until the purge lands.'),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(step1Context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () {
            Navigator.pop(step1Context); // step 1 down…
            showTypedWordConfirm(
              context,
              title: 'Trash "$key"',
              requiredWord: key,
              wordKind: 'the key',
              sentences: [
                'This deletes the original "$key" and its whole version '
                    'history from B2. The parked trash copy keeps restoring '
                    'possible until ≈ $relative.',
                'There is no undo for the original. Type the key to confirm.',
              ],
              onConfirm: onConfirm,
            );
          },
          child: const Text('Continue'),
        ),
      ],
    ),
  );
}

/// How close a purge must be before restoring demands the one-time
/// acknowledge. Overdue purges count too — the honest urgency only grows.
const restoreNearPurgeDays = 2;

/// Restore-from-trash confirm — copy tier, single step: a pure B2-side
/// copy comes back under the original name; versions accumulate (the T017
/// never-overrides law); the trash copy stays for its timer.
/// [purgeAt] (when known) adds the near-deadline acknowledge-once: inside
/// [restoreNearPurgeDays] (or overdue) the Restore button stays dead until
/// the user checks "I know this copy purges soon" — a copy that could
/// vanish never gets restored on autopilot.
Future<void> showRestoreTrashConfirm(
  BuildContext context, {
  required String originalKey,
  DateTime? purgeAt,
  required VoidCallback onConfirm,
}) {
  final near =
      purgeAt != null && purgeDaysAway(purgeAt) <= restoreNearPurgeDays;
  final relative = purgeAt == null ? null : relativePurgeWindow(purgeAt);
  return showDialog<void>(
    context: context,
    builder: (dialogContext) => _RestoreTrashDialog(
      originalKey: originalKey,
      near: near,
      relative: relative,
      onConfirm: onConfirm,
    ),
  );
}

class _RestoreTrashDialog extends StatefulWidget {
  const _RestoreTrashDialog({
    required this.originalKey,
    required this.near,
    required this.relative,
    required this.onConfirm,
  });
  final String originalKey;
  final bool near;
  final String? relative;
  final VoidCallback onConfirm;

  @override
  State<_RestoreTrashDialog> createState() => _RestoreTrashDialogState();
}

class _RestoreTrashDialogState extends State<_RestoreTrashDialog> {
  bool _acknowledged = false;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Restore from trash…'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '"${widget.originalKey}"',
            style: const TextStyle(fontWeight: FontWeight.bold),
          ),
          const SizedBox(height: 8),
          Text(
            'An \u2248instant copy (never moved) of the parked trash version '
            'comes back as "${widget.originalKey}" \u2014 if something is already '
            'there, the restored copy lands as the newest version and '
            'nothing older is ever dropped.',
          ),
          const SizedBox(height: 8),
          const Text(
            'The trash copy stays exactly where it is until its own purge '
            'timer (restoring never deletes).',
          ),
          if (widget.near) ...[
            const SizedBox(height: 8),
            Text(
              'This copy purges ≈ ${widget.relative} — restoring now is '
              'safe, but waiting too long leaves nothing to restore.',
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
            CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              dense: true,
              value: _acknowledged,
              onChanged: (checked) =>
                  setState(() => _acknowledged = checked ?? false),
              title: const Text('I know this copy purges soon'),
            ),
          ],
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: !widget.near || _acknowledged
              ? () {
                  Navigator.pop(context);
                  widget.onConfirm();
                }
              : null,
          child: const Text('Restore'),
        ),
      ],
    );
  }
}

/// Empty-trash confirm — two steps; step 2 is the typed bucket name (the
/// T013 tier: every parked copy the listing knows dies at once). The
/// honest count + bytes come from the live walk; the truncated case never
/// reaches here (the button disables with the truncation caption).
Future<void> showEmptyTrashConfirm(
  BuildContext context, {
  required String bucketName,
  required String bucketId,
  required int count,
  required BigInt bytes,
  required VoidCallback onConfirm,
}) {
  return showDialog<void>(
    context: context,
    builder: (step1Context) => AlertDialog(
      title: const Text('Empty trash…'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Destroys every parked copy in $bucketName\u2019s trash \u2014 '
            '$count item${count == 1 ? '' : 's'}, freeing about '
            '${bytes.prettyBytes()}.',
          ),
          const SizedBox(height: 8),
          const Text(
            'There is no undo. Restore anything first if you still want it.',
          ),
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
          icon: const Icon(Icons.delete_forever_outlined),
          label: const Text('Continue'),
          onPressed: () {
            Navigator.pop(step1Context); // step 1 down…
            showTypedWordConfirm(
              context,
              title: 'Empty the trash of "$bucketName"',
              requiredWord: bucketName,
              wordKind: 'the bucket name',
              sentences: [
                'Destroys $count parked item${count == 1 ? '' : 's'} '
                    '(${bytes.prettyBytes()}) from '
                    '$bucketName\u2019s trash.',
                'Type the bucket name to confirm.',
              ],
              onConfirm: onConfirm,
            );
          },
        ),
      ],
    ),
  );
}
