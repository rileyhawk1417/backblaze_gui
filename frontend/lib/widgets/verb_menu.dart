import 'package:flutter/material.dart';

/// T016 UI slice — the row verb menu.
///
/// A floating Popover, never an inline menu: the ROW keeps its size at all
/// times; the menu escapes the row box as an overlay route and closes on
/// outside tap, Scroll, or Escape (standard PopupMenuRoute behavior). The
/// same trigger (kebab on hover, right-click) serves file and folder rows.
///
/// Copy/Move/Rename are live since 4b: each opens its single informative
/// dialog (collision card included). Permanently delete stays disabled —
/// its two-step destructive confirm (T013 law tier) lands with a later
/// slice.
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
    items: const [
      PopupMenuItem<RowVerb>(value: RowVerb.copy, child: Text('Copy…')),
      PopupMenuItem<RowVerb>(value: RowVerb.move, child: Text('Move…')),
      PopupMenuItem<RowVerb>(value: RowVerb.rename, child: Text('Rename…')),
      PopupMenuDivider(),
      PopupMenuItem<RowVerb>(
        enabled: false,
        value: RowVerb.deletePermanently,
        child: Tooltip(
          message: 'Its two-step confirm flow lands with a later slice',
          child: Text('Permanently delete…'),
        ),
      ),
    ],
  );
}
