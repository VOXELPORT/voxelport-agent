# VoxelPort agent: design

## Why

Other apps (PocketMC first) should be able to offer VoxelPort the way they offer playit.gg: run a small program that
only does the tunnel. VoxelPort must be able to ship fixes to that program without the app releasing an update.

## Goals

- A small program: tunnel, Discord sign-in, Geyser start settings. Nothing else.
- Updates reach users through a signed release, with no change to the host app.
- An older host app keeps working with every newer agent.

## Not goals

- Server management (that stays in the desktop and terminal apps).
- Linux or macOS builds: PocketMC is Windows only.
- A background service. The host app starts and stops the agent.
- New screens in host apps without their release.

## Approaches considered

| Approach | Good | Bad |
|---|---|---|
| **Signed updates (chosen)** | Fixes reach users at once | Host app must trust our signing key |
| Pinned version per host release | Host reviews every version | Fixes wait for their release |
| Agent replaces itself | Host app does less | Host cannot check what it runs; harder to roll back |

## The program

- Repository `VOXELPORT/voxelport-agent`, one Rust binary, `voxelport-agent.exe`, MIT.
- Tunnel and account code come from `voxelport-core` as a git dependency pinned to a commit, so there is one copy.
- Commands, as already built and tested in the terminal app: `tunnel`, `account status|sign-in|sign-out`,
  `launch-args`, plus `version`. `--data <folder>` is required.
- The `tunnel`, `account` and `launch-args` commands then leave the terminal app (they were never released).

## Agreement with host apps (protocol 1)

- One JSON object per line out; commands as text lines in; closing stdin stops it.
- First line of every run: `{"event":"hello","protocol":1,"version":"1.0.0"}`.
- Within protocol 1 we only add events, fields and options. Never rename or remove. Hosts ignore what they do not know.
- Saved files (sign-in, server identities, custom address) stay readable by newer versions, so addresses survive updates.
- A breaking change means protocol 2 on a separate update channel; protocol 1 keeps getting fixes.

## Updates

- Channel: `https://cli.voxelport.in/agent/v1/stable.json` with `{version, protocol, url, sha256, size}`, and
  `stable.json.sig`.
- Signature: ECDSA P-256 over the exact bytes of `stable.json` (built into .NET 8, so hosts add no library).
- Hosts embed two public keys, one in use and one spare for replacing a lost or leaked key.
- The host checks when it starts and once a day. It downloads to a per-version folder, checks signature, size and
  SHA-256, and uses it from the next tunnel start. A running tunnel is never interrupted.
- A host never accepts a lower version than it has. To undo a bad release we publish a higher one.
- If a new version does not say hello, the host goes back to the previous one.
- If the check fails (offline, server down), the installed version is used. A server start never waits on an update.
- PocketMC gets an "update VoxelPort automatically" setting, on by default.

## Signing key and releasing

- The private key is made on the owner's PC, kept outside every repository and server, with one offline backup.
- Releasing is one script on that PC: build, hash, sign, upload, then download it back and verify.
- Whoever holds the key can run code on every user's PC. Losing both keys needs a host app release.

## Changes in PocketMC

- Replace the pinned URL and hash with the signed channel; everything else built so far stays.

## How it is checked

- Agent: the existing unit tests, and the end-to-end tests against a local relay.
- Updater: tests for a wrong signature, wrong hash, lower version, wrong protocol, a version that does not start, and
  being offline.
- One real run: publish 1.0.0, install it from PocketMC, publish 1.0.1, watch it update.

## Left to the builder

Folder names, the release script's details, and how the check is scheduled.
