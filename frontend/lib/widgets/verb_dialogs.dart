import 'package:flutter/material.dart';

import '../src/rust/api/browse_surface.dart' as browse;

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
