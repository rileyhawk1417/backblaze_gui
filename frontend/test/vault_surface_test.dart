import 'package:backblaze_gui/state/app_state.dart';
import 'package:backblaze_gui/src/rust/api/vault_surface.dart' as vault;
import 'package:flutter_test/flutter_test.dart';

/// T012 slice 3 — the pure launch-decision seam. Offline by construction:
/// no Rust calls, no FFI.
vault.SavedConnectionDto _saved(String id) => vault.SavedConnectionDto(
      connectionId: id,
      displayName: 'conn $id',
      keyId: 'key-$id',
      apiUrl: 'https://api.example.test',
      downloadUrl: 'https://dl.example.test',
      lastAuthorized: '2026-12-02T00:00:00Z',
    );

void main() {
  test('auto-restore fires only for exactly one saved connection, cold', () {
    final one = [_saved('a')];
    expect(
      AppState.autoRestoreCandidate(one, connected: false),
      same(one.first),
    );
    expect(
      AppState.autoRestoreCandidate(one, connected: true),
      isNull,
      reason: 'a live session wins — no restore over it',
    );
  });

  test('zero or several saved connections never auto-restore', () {
    expect(AppState.autoRestoreCandidate(const [], connected: false), isNull);
    final two = [_saved('a'), _saved('b')];
    expect(
      AppState.autoRestoreCandidate(two, connected: false),
      isNull,
      reason: 'several saved rows need an explicit user pick',
    );
  });

  test('vault status DTO carries the banner fields the page reads', () {
    final degraded = vault.VaultStatusDto(
      backend: 'file',
      degraded: 'OS keyring unavailable',
      passphraseRequired: true,
    );
    expect(degraded.degraded, 'OS keyring unavailable');
    expect(degraded.passphraseRequired, isTrue);
    final keyring = vault.VaultStatusDto(
      backend: 'keyring',
      degraded: null,
      passphraseRequired: false,
    );
    expect(keyring.degraded, isNull);
    expect(keyring.passphraseRequired, isFalse);
  });
}
