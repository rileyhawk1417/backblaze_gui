import 'package:flutter/material.dart';

/// T016 UI slice (4a) — the row verb menu.
///
/// A floating Popover, never an inline menu: the ROW keeps its size at all
/// times; the menu escapes the row box as an overlay route and closes on
/// outside tap, Scroll, or Escape (standard PopupMenuRoute behavior). The
/// same trigger (kebab on hover, right-click) serves file and folder rows.
///
/// 4a renders the verbs DISABLED — their dialogs are slice 4b; the
/// destructive tier stays reserved for whole-connection forget (T013 law),
/// so Permanently delete carries its own confirm flow when it lands.
enum RowVerb { copy, move, rename, deletePermanently }

/// Opens the verb menu anchored near [position] (global coordinates — the
/// caller maps its kebab's RenderBox). Returns the picked verb, or null
/// when dismissed outside.
Future<RowVerb?> showRowVerbMenu(BuildContext context, Offset position) {
  final overlay =
      Overlay.of(context).context.findRenderObject()! as RenderBox;
  return showMenu<RowVerb>(
    context: context,
    position: RelativeRect.fromLTRB(
      position.dx,
      position.dy,
      overlay.size.width - position.dx,
      overlay.size.height - position.dy,
    ),
    items: [
      const PopupMenuItem<RowVerb>(
        enabled: false,
        value: RowVerb.copy,
        child: Tooltip(
          message: 'Its dialog lands with the next UI slice (T016 4b)',
          child: Text('Copy…'),
        ),
      ),
      const PopupMenuItem<RowVerb>(
        enabled: false,
        value: RowVerb.move,
        child: Tooltip(
          message: 'Its dialog lands with the next UI slice (T016 4b)',
          child: Text('Move…'),
        ),
      ),
      const PopupMenuItem<RowVerb>(
        enabled: false,
        value: RowVerb.rename,
        child: Tooltip(
          message: 'Its dialog lands with the next UI slice (T016 4b)',
          child: Text('Rename…'),
        ),
      ),
      const PopupMenuDivider(),
      const PopupMenuItem<RowVerb>(
        enabled: false,
        value: RowVerb.deletePermanently,
        child: Tooltip(
          message: 'Its confirm flow lands with the next UI slice (T016 4b)',
          child: Text('Permanently delete…'),
        ),
      ),
    ],
  );
}
