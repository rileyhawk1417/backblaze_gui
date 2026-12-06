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
  String toLeftPaddedString(int width) => toString().padLeft(width, "0");
}
