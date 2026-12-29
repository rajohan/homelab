# Operator terminal

The dashboard's **Terminal** page opens an interactive login shell on a configured host. Each
shell has the same access as an SSH login with that host's operator account. That account's
existing `sudo` rules decide what it can change. Reach containers, LXC guests and VMs from their
host's shell, for example with `docker exec`, `pct enter` or `qm terminal`.

The terminal is opt-in. Without `deploy/compose.terminal.yaml` the page reports that no terminal
host is configured. The dashboard process never receives the SSH identities.

## Authority

- **Who.** Only signed-in dashboard operators listed in the terminal host's `owners` can open
  shells. Machine tokens and Mira cannot use the terminal.
- **Recent MFA.** Opening a shell, switching to another shell and resuming a disconnected
  shell each need a security verification from the last five minutes. This uses Auth's
  existing step-up check and the dashboard's shared verification prompt. Both the dashboard
  and the terminal host check it with Auth independently.
- **One shell takes input.** Per dashboard sign-in, one shell is attached at a time. Selecting
  another tab attaches that shell again, which needs the same recent verification. The
  terminal host detaches the previous shell and ignores input from any view that no longer
  holds its shell, so switching cannot be skipped by sending input directly. Input the shell
  has not read yet, such as the rest of a paste, stops at the switch too. Only a shell the
  operator opens or selects takes over. When the page opens, a running shell comes back as a
  tab or a tab reconnects by itself, it takes neither a shell that another view holds nor
  input from the shell chosen last; it waits until it is selected. If a tab's attempt that
  began earlier still takes input after the operator selected another tab, the selected tab
  takes it back. A shell that is being closed cannot be attached.
- **Binding.** A shell belongs to the dashboard sign-in that opened it and to one configured
  target. Another sign-in, including another browser of the same operator, cannot see or
  resume it.
- **Sign-out.** The dashboard checks the sign-in every two seconds while a view is attached.
  Sign-out, revocation or an account that loses access ends the shell. The terminal host also
  checks every shell's sign-in every 15 seconds, including detached ones. If Auth cannot be
  reached for about a minute, it ends the shells.
- **Idle lock.** An attached shell locks when its operator has not used it for 15 minutes,
  or for the time set in `HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS`.
  Only keys, pastes and the pointer in the terminal count; output, resizes and connection
  upkeep never do. The terminal host detaches the view and the page hides the shell behind
  a lock screen. The shell and its work keep running. Unlocking attaches again, which needs
  the same recent verification. Only the operator's **Unlock** does that: a view that
  reconnects or reloads by itself stays locked. While the operator uses the shell there is no prompt. A
  locked shell stays until it is unlocked or closed, it exits, or the sign-in ends.
- **Audit.** The operations audit records when a shell is opened (`terminal.opened`),
  attached again (`terminal.resumed`), locked (`terminal.locked`), ended (`terminal.ended`)
  or lost with its sign-in (`terminal.revoked`). Each row has the operator, the target, the
  time on the terminal host, the shell's session ID and the reason. Commands, input, output
  and credentials are never recorded. The terminal host has no database: it keeps the latest
  256 records in memory and the dashboard collects them over the private socket when a view
  attaches or ends and every 15 seconds, which covers shells without a view. Each batch
  commits together. A retry reuses the same event IDs. Uncollected events can be lost
  if the 256-record buffer wraps or the host restarts. The dashboard logs a warning
  when it detects a gap after a previous batch from the same host process. Shells ended
  by stopping the host appear only in the terminal host's log.
- **Idle sign-in.** Typing in a shell does not renew the dashboard sign-in's idle lifetime.
  When the sign-in idles out (after one hour by default), its shells close.

## How it works

```text
browser (xterm.js) ── WebSocket ──> dashboard ── private Unix socket ──> terminal host
                                                                   └── ssh -tt ──> host
```

The browser sends keystrokes as binary WebSocket messages and resizes as JSON. The dashboard
relays one view per WebSocket and keeps no shell state. The terminal host runs
`/usr/bin/ssh -tt` on a local pseudoterminal with the target's dedicated identity and pinned
host key. It uses the same hardened options as the worker's SSH client: no agent, no
forwarding, no user or system SSH configuration, and strict host-key checking. The remote
`TERM` is `xterm-256color`.

The terminal host keeps the latest 256 KiB of each shell's output. When a view disconnects,
the shell keeps running for two minutes. The browser reconnects automatically and resumes
from the last byte it received; if that output is no longer retained, the screen is cleared
and redrawn from what is. After two minutes the shell is closed. One view is attached at a
time. Resuming in another tab moves the shell there.

Shells in other tabs keep running while their sign-in has a shell attached. When one of them
writes more than 256 KiB in the meantime, switching back shows the most recent 256 KiB. The
dashboard pings the browser every 20 seconds and detaches a view that stays silent for 45
seconds or does not take a message for as long, so the two-minute window also starts when a
laptop sleeps or the network drops without closing the connection. A shell that has exited
stays resumable for two minutes, so a browser that lost the connection before the exit status
arrived can still read it. That includes a shell that exits in a tab in the background.

Each operator can run eight shells and the host 32 in total. Every tab can be closed without
selecting it. Closing a tab ends its shell, also when the tab is not attached or the shell is
still opening. If the terminal host cannot confirm that, the tab stays and says so. Leaving the page only disconnects the
shells. When the page opens again within two minutes, they come back as tabs, and the selected
one attaches unless another view holds it. A running shell without a tab, for example after
the connection dropped while it opened, also comes back as a tab. The terminal host logs when
a shell opens, with the target and operator ID, and when it closes. It never records input or
output.

Copy with **Ctrl+Shift+C** and paste with **Ctrl+Shift+V**, because **Ctrl+C** belongs to the
shell. On touch screens, tap to type, swipe to scroll history or hold a word to
select output and use the device's **Copy** or **Paste** menu. Pasting sends
one plain-text line to the active shell without pressing Enter. The terminal
rejects line breaks, control characters and bidirectional formatting controls
on touch paste. Check the active tab and command before submitting.

## Paired Windows access

[Windows setup](windows-setup.md) uses this same terminal host to manage
operator-approved PC keys. The dedicated browser endpoint
`POST /api/terminal/ssh-access` requires the configured Dashboard owner and
recent MFA, including for listing keys. The terminal host independently
verifies the session and its operator allowlist. No agent tool exposes the
endpoint. A grant consumes a single-use request bound to the current Windows
connection and public fingerprint. The browser cannot supply a key, address,
account or shell command.

Closing the dialog can leave the previous check finishing on the hosts.
Opening it again waits up to 18 seconds for that operation and rechecks
the session before reading the keys. A grant or removal never queues
behind another operation and never retries automatically.

On a rebuilt Main restore the existing `/etc/homelab-terminal` bundle alongside
the Dashboard configuration. The Windows inventory expects the private IPv4
address on port 22, one plain Ed25519 pin per address and the same host key
in both inventories. Target IDs match the Windows aliases and use `rajohan`,
except `ha` which maps to `homeassistant` as `root`. Preserve the terminal
host's operator access separately from managed PC keys.

The managed file is `.ssh/authorized_keys2` in the operator home or
`/data/.ssh/authorized_keys2` in the Home Assistant SSH app. The server must
include this path in `AuthorizedKeysFile`. Homelab locks the directory,
checks the owner, modes and complete file, and replaces only its own entries.
Foreign files and keys in the primary or system key files stay untouched.
Each change records the target, PC, fingerprint and outcome in the operations
audit. The managed files on the hosts are authoritative. After a snapshot
restore, check **SSH access** before reopening operator access. A restored
snapshot can bring back a previously revoked key.

### Recover paired access during bootstrap

Restore the host's SSH identity and approved Terminal profile with the
private recovery inputs before running `homelab-host bootstrap`. Use
`/etc/homelab-ssh-access.json` on each Linux target. PVE also holds
`/etc/homelab-ha-ssh-access.json` for the Home Assistant SSH app. Keep
both files outside Git, owned by root with group root, mode 0600 and a
single link. The JSON object contains only these four public fields.

| Field             | Approved value                                                           |
| ----------------- | ------------------------------------------------------------------------ |
| `host`            | Target alias, or `ha` for the app                                        |
| `hostFingerprint` | OpenSSH SHA256 fingerprint of the target's Ed25519 host key              |
| `source`          | Exact private IPv4 source of Terminal's connection as seen by the target |
| `terminalKey`     | Base64 field of the dedicated Terminal public key for that target        |

Bootstrap verifies the alias and host fingerprint. It restores the restricted
Terminal rule in the managed file as the operator, or accepts an identical
rule already in the primary file. It never rewrites the primary file. If the
key already has different restrictions, keep the host isolated and review
them. A changed host identity requires independent verification and a new
approval. A missing profile leaves SSH untouched and appears in `missingSecrets`.

PVE verifies the registered guest, SSH app and host key. It can install a
missing receiver or replace a recognized older version using the checksums
of its own release archive. The SSH app must already exist and retain
`/data`. Existing unknown files block recovery. Core and shared folders stay
untouched.

If a target is offline, see `files.waiting`. The host-files timer retries
only the approval recorded by bootstrap. The private markers are
`restore-terminal` and `restore-terminal-ha` under
`/var/lib/homelab-host-files`. To cancel pending recovery, withdraw the
profile and confirm its marker is gone after the next apply. Changing the
profile requires a new bootstrap. A regular upgrade does not start recovery
or restore revoked access. Withdrawing the profile does not revoke a live
key. To revoke Terminal, also retire its authorized rule and review PC grants.

Verify interactive Terminal and **Settings → Connections → Computers → SSH
access** separately. A recovered service identity can inspect the host.
New Windows keys still require review in Settings.

### Activate paired access on a target

This is a separately approved change to operator access. A dashboard upgrade
alone leaves existing terminal-only keys in place. A key restricted to
`test -t 0 && cd / && exec /bin/bash -l` permits an interactive shell but
rejects every background operation, including inspection. Keep that rule on
hosts which should have only a terminal.

Use the [verified Linux release archive](host-recovery.md#installing-the-host-tool)
for the target architecture. On Linux the receiver is a subcommand of
`/usr/local/libexec/homelab-host`. It runs as `rajohan` without sudo.
For the Home Assistant SSH app, install the matching static
`homelab-ssh-access` as `/data/homelab-ssh-access` (root, mode 0700) in
the app's private storage. Verify its checksum there. Do not install it in
Core or a shared directory. The app's `/root/.ssh` must resolve to
`/data/.ssh`. Bootstrap can recover this receiver. On running hosts it stays
outside the two programs in the preview update plan. Verify any later
receiver change separately.

Keep an independent console available. Preserve the terminal public key,
its `from=` restriction and its other restrictions. Change the forced
command on **that line only**. Do not add an unrestricted duplicate.
The following examples use a documentation address and a placeholder for
the public key. Each example is one line. If an app generates the primary
key file on startup, update its persistent configuration and confirm that
the rule survives a restart during an approved maintenance window.

**Linux operator**

```text
restrict,pty,from="192.0.2.2",command="if test -t 0; then test -z \"${SSH_ORIGINAL_COMMAND-}\" && cd / && exec /bin/bash -l; else exec /usr/local/libexec/homelab-host ssh-access; fi" ssh-ed25519 PUBLIC_KEY
```

**Home Assistant SSH app**

```text
restrict,pty,from="192.0.2.2",command="if test -t 0; then test -z \"${SSH_ORIGINAL_COMMAND-}\" && cd / && exec /bin/bash -l; else exec /data/homelab-ssh-access; fi" ssh-ed25519 PUBLIC_KEY
```

A shell needs a terminal and no supplied command. Without a terminal the
receiver accepts exactly `homelab-ssh-access-v1` and one bounded request
to inspect, grant or revoke. It never evaluates the original command.
The terminal host checks the receiver greeting before sending any data.
Only PC identifiers and fingerprints come back. A failed connection leaves
access unknown. Check again before making another change.

### Verify and roll back

1. Confirm **Terminal** can still open an interactive shell. Check that
   ordinary non-interactive commands fail with this identity and that
   **SSH access** reports the host, even when it has no managed keys.
2. With a separately authorized disposable PC, verify login fails before
   approval, works after a grant to one host and fails again on a fresh
   connection after revocation. Check that other hosts and any existing
   operator keys remain unchanged. Confirm both audit outcomes.
3. For rollback, inspect and revoke any grants that should end first.
   Restore the saved terminal-only rule and verify interactive login again.
   Restoring the rule stops management. It does not revoke existing grants.
   Keep the operator recovery channel until access has been verified.

## Deployment

1. Create a dedicated SSH key for each target (or one key for the terminal host). Do not reuse
   the worker's update identity or Mira's administration keys.
2. On each host restrict the dedicated public key in the operator's
   `authorized_keys` to the terminal host address and the intended shell.
   For a terminal-only Bash host use
   `restrict,pty,from="192.0.2.2",command="test -t 0 && cd / && exec /bin/bash -l" ssh-ed25519 PUBLIC_KEY`.
   For paired PCs, follow [target activation](#activate-paired-access-on-a-target).
3. Pin each host key in a `known_hosts` file. Compare it with the fingerprint printed on the
   host itself (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`).
4. Put the keys and `known_hosts` in a private directory owned by UID 1000 with mode `0700`.
   Private keys need mode `0600`, or OpenSSH refuses them.
5. Write the target list. Mount it read-only; it contains no secrets.

```json
{
    "owners": ["00000000-0000-4000-8000-000000000001"],
    "targets": [
        {
            "id": "main",
            "label": "Main",
            "host": "192.0.2.2",
            "user": "operator",
            "port": 22,
            "identityFile": "/run/secrets/terminal/main",
            "knownHostsFile": "/run/secrets/terminal/known_hosts"
        },
        {
            "id": "home-assistant",
            "label": "Home Assistant",
            "host": "192.0.2.30",
            "user": "operator",
            "identityFile": "/run/secrets/terminal/home-assistant",
            "knownHostsFile": "/run/secrets/terminal/known_hosts"
        }
    ]
}
```

List every host the page should offer, including Home Assistant's own SSH endpoint; the page
shows only configured targets. Replace the synthetic owner with the intended Homelab account ID. `owners` takes 1–16 account
IDs and `targets` up to 64 entries. An `id` is lowercase letters, digits and hyphens and starts
with a letter. `port` defaults to 22. Paths must be absolute. Use each host's own SSH endpoint,
for example Home Assistant's rather than the Proxmox host that runs it. The terminal host
refuses to start if the file is invalid.

Start it with the dashboard's deployment and the same dashboard image:

```bash
HOMELAB_TERMINAL_CONFIG=/srv/homelab/terminal.json \
HOMELAB_TERMINAL_KEYS=/srv/homelab/secrets/terminal \
docker compose -f deploy/compose.yaml -f deploy/compose.dashboard-image.yaml \
    -f deploy/compose.terminal.yaml up -d --no-build dashboard terminal-host
```

Set `HOMELAB_TERMINAL_IDLE_TIMEOUT_SECONDS` to change how long a shell may stay unused
before it locks. It is a whole number of seconds from 60 to 86400 and defaults to 900. The
terminal host refuses to start with any other value. The lock screen states the configured
time.

The overlay passes `HOMELAB_DASHBOARD_AUTH_ISSUER` and `HOMELAB_DASHBOARD_ORIGIN` to the terminal
host, which verifies sign-ins with Auth directly. It shares a private socket volume with the
dashboard and gives the dashboard only `HOMELAB_TERMINAL_SOCKET`. The terminal host needs no
database and no dashboard secrets.

Keep the terminal host on the dashboard's image, because the dashboard and the terminal host
speak a private protocol that changes with releases. With [release deployment](release-deployment.md),
add the service to the dashboard recipe as `{ "name": "terminal-host", "app": "dashboard" }`,
and add the systemd unit that owns it to `units`. A release then replaces it together with the
dashboard and verifies its image and health check.

## Qualification

After deploying, as a listed operator:

1. Open **Terminal**, choose each host and open a shell. Confirm that the prompt asks for
   verification when the last one is older than five minutes, both when opening a shell and
   when selecting another open tab. Leave a shell untouched for the idle time with a command
   running: it should lock, unlock after verification and show the command still running.
2. In each shell, check `whoami`, `tty` and `sudo -l`. Resize the window and confirm that
   `stty size` follows.
3. Run `top`, then close the browser tab. Reopen **Terminal** within two minutes. The shell
   should be back as a tab with `top` still running. Open **Terminal** in a second window as
   well: the first window should keep the shell until you resume it in the second. Close
   each tab and confirm that its shell ends on the host.
4. Sign out in another tab. The open shell should close within a few seconds.
5. Sign in as an account that is not in `owners`. The page should report that terminal access
   is not granted.

Check that each target's interactive login and shell work. Some appliances give the operator
account a restricted shell or none.
