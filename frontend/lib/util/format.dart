/// BigInt-aware human formatting. Sizes cross the bridge as `BigInt` on
/// purpose (numbers law: u64 → BigInt, never truncated) — so the helpers
/// speak BigInt too.
extension BigBytes on BigInt {
  /// Binary units per the desktop-file-manager convention (KiB/MiB/GiB/TiB).
  /// Values below the first step come back unit-less ("512 B").
  String prettyBytes() {
    var value = this;
    if (value < BigInt.from(1024)) return "$value B";
    const steps = ["KiB", "MiB", "GiB", "TiB"];
    var step = -1;
    var scaled = value.toDouble();
    while (scaled >= 1024 && step < steps.length - 1) {
      scaled /= 1024;
      step++;
    }
    final text = scaled.toStringAsFixed(scaled >= 100 ? 0 : 1);
    final trimmed = text.endsWith(".0")
        ? text.substring(0, text.length - 2)
        : text;
    return "$trimmed ${steps[step]}";
  }

  String prettyTimestampMs() {
    final ms = toInt();
    final dt = DateTime.fromMillisecondsSinceEpoch(ms);
    return "${dt.year.toLeftPaddedString(4)}-"
        "${dt.month.toLeftPaddedString(2)}-"
        "${dt.day.toLeftPaddedString(2)} "
        "${dt.hour.toLeftPaddedString(2)}:${dt.minute.toLeftPaddedString(2)}";
  }
}

extension NumPad on int {
  String toLeftPaddedString(int width) => toString().padLeft(width, '0');
}

/// UTC day key matching the daily_usage ledger's `day` TEXT PRIMARY KEY
/// (`YYYY-MM-DD`). The card's "Today" label, the cap editor and the cap-hit
/// stamp must all agree on it (T030).
String utcDayStamp(DateTime local) {
  final utc = local.toUtc();
  return '${utc.year.toLeftPaddedString(4)}-'
      '${utc.month.toLeftPaddedString(2)}-'
      '${utc.day.toLeftPaddedString(2)}';
}

// --- T028 s4 / T029 honesty helpers: the purge window is server-side
// timing, so every surface shows it as
// `≈ <relative — date>` ("in 3 days — Dec 12", "today — Dec 9",
// "any moment now — Dec 14" when overdue). Never a bare date.
const _purgeMonths = [
  'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
  'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec',
];

/// `"Mon D"` — the absolute half of the ≈ purge phrasing.
String formatMonthDay(DateTime dt) => '${_purgeMonths[dt.month - 1]} ${dt.day}';

/// Calendar days from [now] (default: real now) to the purge day —
/// negative when the purge is already overdue.
int purgeDaysAway(DateTime purge, {DateTime? now}) {
  final ref = now ?? DateTime.now();
  final today = DateTime(ref.year, ref.month, ref.day);
  final day = DateTime(purge.year, purge.month, purge.day);
  return day.difference(today).inDays;
}

/// The honest relative form: `"in 3 days — Dec 12"`, `"today — Dec 9"`,
/// or `"any moment now — Dec 14"` once the window has passed.
String relativePurgeWindow(DateTime purge, {DateTime? now}) {
  final rel = switch (purgeDaysAway(purge, now: now)) {
    < 0 => 'any moment now',
    0 => 'today',
    1 => 'in 1 day',
    final days => 'in $days days',
  };
  return '$rel — ${formatMonthDay(purge)}';
}

/// A trash copy's ≈ purge moment: trashed ts + the full window (1 hide day
/// + 7 purge days ≈ 8 days). Server-side timing — the "≈" never comes off.
DateTime trashPurgeDateTime(BigInt trashedMs) =>
    DateTime.fromMillisecondsSinceEpoch(
      trashedMs.toInt() + 8 * 24 * 3600 * 1000,
    );
