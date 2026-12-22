# VS Code sync

In **Settings → Connections → Computers**, connect the Windows app and turn on
**Sync to code-server**. Only the dashboard owner configured for Main can do
this. Starting sync, changing an extension decision, stopping sync and
requesting a restore require fresh verification. None grants remote control
of the PC. Closing the app or disconnecting its computer stops new transfers.

The Windows default profile is the source. Only the [portable settings](../backend/versions/src/editor.rs)
and extension IDs and versions travel to Main. They are filtered on the PC
and validated again on receipt and import. No Gist, extension binaries, SSH
credentials, sessions, history or workspace files are part of a profile.
Dashboard stores a single last good copy, independent of the pairing. The UI
shows the key names and versions. The worker queue gets a revision ID.

- Windows checks for changes every 20 seconds while enabled. Two matching
  samples are required. Missing VS Code, invalid settings, an empty portable
  settings set or a missing or corrupt index cannot clear the saved copy.
  Removing the last extension is valid when the index explicitly lists none.
- Main preserves settings outside the portable set. Removing a previously
  synced field on Windows also removes it from code-server. Do not maintain
  competing values for those fields on Main.
- The first import carries forward only previously reviewed IDs already
  installed on both machines. Check the linked **Open VSX** publisher for
  each new extension before approving it. Approval follows the ID across
  version changes. Windows Marketplace and Open VSX can have different
  publishers and available versions.
- The worker checks at most two changes per pass. It requires the exact
  version and skips bundles and extensions that would add dependencies.
  It retries transient failures after 30 minutes and rechecks unavailable
  versions and drift after 12 hours while the source is connected.
- Removing an extension on Windows removes it on Main only if this activation
  installed it and its version, directory and installation timestamp still
  match. Updating a pre-existing extension does not transfer ownership.
  Ignoring an extension or stopping sync leaves installed files in place.
  A dispatched import can finish. A new activation starts without removal
  rights over existing installations.

## Replace a PC

Stop sync or revoke the old computer. Pair and connect the replacement in
the current app. Install standard VS Code and choose **Restore profile**
before enabling sync. Review the saved names and versions. Restore installs
missing extensions from the Windows Marketplace and adds missing settings,
preserving local values and comments. The ticket works once for the selected
pairing and expires after two minutes if unused. A partial restore can be
retried. Check the result before making this PC the source. A restore alone
never enables uploads.

## Provision and verify Main

1. Apply the Dashboard schema, including the [editor profile tables](../backend/sql/migrations/dashboard/0045-editor-sync.sql).
   Confirm the configured owner and the `main-apt` target. Use the Dashboard,
   worker, Main host tool and Windows client from the same release.
2. Check the [computer proxy](../backend/host/files/main/etc/nginx/sites-available/mira-computer-https)
   and [updater rules](../backend/host/files/main/etc/sudoers.d/homelab-updater-rust).
   Keep the listener and peer restrictions. Only the fixed `code-server-sync`
   entry point receives updater privileges. The import runs as the editor owner.
3. Pair the PC. With the owner's consent, enable sync, change one portable
   setting, check the result on Main, then restore the value and check again.
   Compare the profile timestamp and **Worker activity**. Confirm that an
   unapproved extension waits for a decision and that local extensions are
   preserved.
4. If the check fails, stop sync and let any dispatched import finish before
   restoring the affected settings or rolling back. Keep a single importer
   for the profile.

The Windows app and the Main worker handle transfers. No other synchronization service or scheduled Windows task is needed.
