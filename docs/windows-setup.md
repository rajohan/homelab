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
4. The app verifies a fresh round trip on each host using only the agent,
   the approved public key, the pinned server and a fixed echo operation.
   Short names, full home names and the listed IPv4 and
   IPv6 addresses use the same pinned host key. Home Assistant accepts both
   `ha` and `homeassistant` as shortcuts.
5. **Server access is separate.** Obtain approval for each intended account
   before installing the public `id_ed25519_home.pub` key. Compare its
   fingerprint locally and on the target. No key is uploaded automatically.
   Removing a PC pairing does not revoke separately granted SSH access.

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
Dashboard secrets and TLS certificate on a rebuilt Main. The `ssh-hosts` endpoint is for the configured owner's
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
approved list and review existing PCs' pin files. The app never silently replaces
a trusted key. Removing this setting stops new setups and leaves PCs unchanged.
