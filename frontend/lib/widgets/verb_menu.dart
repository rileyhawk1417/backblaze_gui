import 'package:flutter/material.dart';

/// T016 UI slice — the row verb menu.
///
/// A floating Popover, never an inline menu: the ROW keeps its size at all
/// times; the menu escapes the row box as an overlay route and closes on
/// outside tap, Scroll, or Escape (standard PopupMenuRoute behavior). The
/// same trigger (kebab on hover, right-click) serves file and folder rows.
///
/// Copy/Move/Rename are live since 4b: each opens its single informative
/// dialog (collision card included). `versionHistory` + `deletePermanently`
/// are file-row-only (T017 UI slice): history opens the shared version-
/// history dialog; permanent delete rides the exact same two-step confirm
/// component the history dialog uses.
enum RowVerb {
  download,
  downloadDirectory,
  copy,
  move,
  rename,
  versionHistory,
  moveToTrash,
  deletePermanently,
}

/// Opens the verb menu anchored near [position] (global coordinates — the
/// caller maps its kebab's RenderBox). Returns the picked verb, or null
/// when dismissed outside. File rows also get the T017 verbs (version
/// history + permanent delete) while folder rows stay on the fan-out set.
/// [recycleOn] is the observed trash rule on the current bucket (T028 s4
/// delete-verb swap law): when true, "Move to trash…" is the default
/// delete verb and permanent delete stays as the second, danger option;
/// when false the verb set is exactly the T017 set.
Future<RowVerb?> showRowVerbMenu(
  BuildContext context,
  Offset position, {
  bool isFolder = false,
  bool recycleOn = false,
}) {
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final trashItems = recycleOn
      ? <PopupMenuEntry<RowVerb>>[
          const PopupMenuItem<RowVerb>(
            value: RowVerb.moveToTrash,
            child: Text('Move to trash…'),
          ),
          const PopupMenuItem<RowVerb>(
            value: RowVerb.deletePermanently,
            child: Text('Permanently delete…'),
          ),
        ]
      : const <PopupMenuEntry<RowVerb>>[
          PopupMenuItem<RowVerb>(
            value: RowVerb.deletePermanently,
            child: Text('Permanently delete…'),
          ),
        ];
  // T029 s3: folder rows gain the planned directory-download verb — same
  // enqueue-time gate as single files, one decision per child.
  final folderItems = <PopupMenuEntry<RowVerb>>[
    const PopupMenuDivider(),
    const PopupMenuItem<RowVerb>(
      value: RowVerb.downloadDirectory,
      child: Text('Download folder…'),
    ),
  ];
  final fileItems = isFolder
      ? folderItems
      : <PopupMenuEntry<RowVerb>>[
          const PopupMenuDivider(),
          const PopupMenuItem<RowVerb>(
            value: RowVerb.download,
            child: Text('Download…'),
          ),
          const PopupMenuItem<RowVerb>(
            value: RowVerb.versionHistory,
            child: Text('Version history…'),
          ),
          ...trashItems,
        ];
  return showMenu<RowVerb>(
    context: context,
    position: RelativeRect.fromLTRB(
      position.dx,
      position.dy,
      overlay.size.width - position.dx,
      overlay.size.height - position.dy,
    ),
    items: [
      const PopupMenuItem<RowVerb>(value: RowVerb.copy, child: Text('Copy…')),
      const PopupMenuItem<RowVerb>(value: RowVerb.move, child: Text('Move…')),
      const PopupMenuItem<RowVerb>(
        value: RowVerb.rename,
        child: Text('Rename…'),
      ),
      ...fileItems,
    ],
  );
}
