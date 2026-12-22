# Set up a Windows PC

Open **Settings → Connections → Computers** in Homelab for Windows. Each action
has a separate Windows confirmation. Keep the app in the foreground. You do
not need VS Code or a scheduled task. Windows can ask for administrator
approval for missing system components. Homelab itself stays unprivileged.
[Editor restore](editor-sync.md) is independent.

Opening Computers, completing setup or choosing **Check** refreshes the local
status. The app also refreshes when the connected PC changes. Opening in the tray
does not start SSH checks. The settings poll reads the last result. An existing
drive mapping or a configured key replaces the corresponding setup button.

## Set up SSH

Use the Windows app matching the installed Dashboard version. For a preview,
use the installer from that same release. Each target needs [paired access](terminal.md#recover-paired-access-during-bootstrap).
If Terminal opens but **SSH access** cannot inspect any host, check the
forced command and receiver versions before changing anything on Windows.

1. Connect the paired PC in the current Windows app. If needed, Windows asks
   for permission to install only the OpenSSH Client optional feature and to
   start the OpenSSH agent automatically. Approve the Windows prompts to proceed.
   No SSH server is installed. A required restart remains under your control.
2. Choose **Set up SSH**. The app obtains the approved public host keys over
   the private computer connection. If `.ssh/config` or `.ssh/known_hosts_homelab`
   already differs, setup stops. Keep custom files and reconcile them manually.
3. If `.ssh/id_ed25519_home` and its `.pub` file are absent, enter a passphrase
   in the Windows OpenSSH console. OpenSSH generates a new local Ed25519 key.
   The app leaves a complete existing pair in place and stops on an incomplete
   pair. Enter the passphrase again when OpenSSH asks to unlock the key in
   the Windows SSH agent. Homelab never reads the private key contents or
   handles the passphrase. **Unlock key** reuses an existing pair.
4. A new key goes to the paired receiver for review after local confirmation.
   Only the public part travels. With an existing key, choose **Add hosts** and
   confirm the fingerprint in Windows. PCs that already reach every host need
   no change. A request expires after ten minutes, a reconnect, a Dashboard
   restart or a replacement request. Use **Check** and request access again.
5. Choose **Review**, check the PC name and fingerprint, select the intended
   hosts and review the selection. **Grant access** requires recent MFA from
   the configured owner. Home Assistant gives root access to its SSH app.
   Other targets use the configured operator account. Each host is independent.
6. Wait for **Sign-in verified**. The PC tests a fresh round trip using only
   the Windows agent, the approved public key and the pinned server. If setup
   stops after installation, open **SSH access** on this PC and choose
   **Verify sign-in** to retry the check without granting anything again.
   If a host was unreachable, check it again before requesting a new change.

Short names, full home names and the listed IPv4 and IPv6 addresses use the
same pinned host key. Home Assistant accepts both `ha` and `homeassistant`.
The local `ssh-checks.json` stores only a fingerprint and the aliases to check.
It does not grant access.

## Remove access

Open **SSH access** in Computers in the app or browser. Check the PC and
fingerprint, select hosts, choose **Review removal** and **Revoke access**.
Confirm the result on every host. An unconfirmed host may still allow access.
Existing SSH sessions and separately installed keys are unaffected. The host
list remains available for a lost or unpaired PC. Revoking the PC pairing alone
does not remove SSH access. Use both actions when retiring a PC.

## Connect N:

Choose **Connect N:** to map `\\nas.home.rajohan.no\files` for the current Windows
user. Windows can prompt for credentials and reconnects the drive at sign-in.
Use Windows Credential Manager for any credentials you choose to save.
Homelab never receives the password. The current mapping is kept if it already
points to this share. An occupied letter, a conflicting connection, or a saved
offline drive requires review in Windows. Disconnect the drive in File Explorer
if it is no longer needed. This action does not require pairing.

## Configure SSH hosts on Main

Obtain deployment approval before updating the private [computer proxy](../backend/host/files/main/etc/nginx/sites-available/mira-computer-https)
and Dashboard environment. Main's host tool installs the proxy and checks its
peer filter and enabled site during bootstrap and upgrades. Restore the existing
Dashboard secrets, TLS certificate and [terminal configuration and keys](terminal.md#paired-windows-access)
on a rebuilt Main. Restore each target's approved Terminal profile
before bootstrap and check **SSH access** before granting PC access. The `ssh-hosts` endpoint is for the configured owner's
active, version-matched Windows pairing. Keep it on the private listener.

Set `HOMELAB_MIRA_COMPUTER_SSH_HOSTS` in the Dashboard configuration to a
JSON object keyed by `main`, `pve`, `sentinel`, `adguard`, `pbs`, `mesh`,
`monitor`, `db`, `edge`, `nas`, `nextcloud` and `ha`. Each value has three fields.

| Field     | Value                                                                                    |
| --------- | ---------------------------------------------------------------------------------------- |
| `address` | Host IPv4 address in `10.77.0.0/16`                                                      |
| `ipv6`    | Unique local IPv6 address                                                                |
| `key`     | Base64 field from the server's Ed25519 public host key, without the algorithm or comment |

Verify each fingerprint against the host console or an independently trusted
inventory. Never trust an unauthenticated first connection. Each address and
public key must be distinct. Missing or invalid data blocks SSH setup alone.
For a host key rotation, verify the new fingerprint independently, update the
approved list and recovery profile, then review existing PCs' pin files.
The app never silently replaces
a trusted key. Removing this setting blocks setup and access management. It does
not revoke installed keys.
