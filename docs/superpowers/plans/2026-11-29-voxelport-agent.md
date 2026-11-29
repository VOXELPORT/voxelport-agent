# VoxelPort Agent Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** A standalone `voxelport-agent.exe` that PocketMC installs and updates from a signed channel.

**Architecture:** The agent is the terminal app's `tunnel`/`account`/`launch-args` code over `voxelport-core`. PocketMC
swaps its pinned download for a signed manifest and per-version folders.

**Tech Stack:** Rust, `voxelport-core` (git, rev `4236f5f`), Node for the release script, C#/.NET 8.

**Spec:** `docs/superpowers/specs/2026-11-29-voxelport-agent-design.md`

## Global Constraints

- Channel `https://cli.voxelport.in/agent/v1/stable.json` and `stable.json.sig`; fields `version, protocol, url, sha256, size`.
- Signature: ECDSA P-256, SHA-256, DER, over the exact bytes of `stable.json`. Two public keys: in use and spare.
- First output line of every run: `{"event":"hello","protocol":1,"version":"<semver>"}`.
- Private keys live in `~/.voxelport-agent-signing/`, never in a repository or on a server.
- No Claude co-author lines. Nothing pushed or published without the owner's word.

## Review Focus

1. Offline or channel down: the installed agent is used; a server start does not wait on it.
2. A download cut half way leaves nothing that can be run.
3. Antivirus deletes the installed exe: the same version is fetched again.
4. Two servers starting at once download once.
5. A signed manifest pointing at a non-https address is refused.

### Task 1: The agent

**Files:** Create `Cargo.toml`, `src/{main,share,online,public,callback}.rs`, `tools/fake-accounts.mjs`,
`tools/e2e.mjs`, `README.md`, `LICENSE`, `.gitignore` in `voxelport-agent`.
**Produces:** `voxelport-agent [--data <folder>] tunnel|account|launch-args …`, `voxelport-agent version`,
`share::PROTOCOL: u32 = 1`, `Event::Hello`.

- [ ] Test `every_run_starts_by_saying_hello`: `Event::Hello.line() == {"event":"hello","protocol":1,"version":"1.0.0"}`.
- [ ] Move the code, keep its tests, add `hello` and `version`; `cargo test` passes.
- [ ] End-to-end runs against a local relay pass with the agent binary.
- [ ] Commit.

### Task 2: Releasing

**Files:** Create `tools/release.mjs`, `tools/release.test.mjs`.
**Produces:** `keygen(dir) -> {publicKeys: [base64 SPKI, base64 SPKI]}`, `sign(exePath, version, url, keyFile) -> {manifest, signature}`.

- [ ] Test: a signed manifest verifies with the public key; one changed byte does not; `keygen` never overwrites keys.
- [ ] Implement; `node --test tools/` passes. Commit.

### Task 3: PocketMC installs and updates from the channel

**Files:** Create `PocketMC.Infrastructure/Tunnel/VoxelPort/VoxelPortUpdater.cs`; replace `VoxelPortRuntime`; test
`PocketMC.Infrastructure.Tests/Tunnel/VoxelPortUpdaterTests.cs`.
**Consumes:** Task 2's manifest format; Task 1's hello line.
**Produces:** `VoxelPortRuntime.EnsureInstalledAsync(root)` (installs only when nothing is installed),
`Task<bool> CheckForUpdateAsync(root)`, `string ExecutableIn(root)` (the current version).

- [ ] Tests: installs a signed release; refuses a wrong signature, wrong hash, wrong size, lower version, protocol 2,
      non-https url; spare key accepted; offline keeps the installed one; missing exe is refetched; a version that does
      not say hello is rolled back; concurrent installs download once; partial files are never current.
- [ ] Implement; versions in `tunnel/agent/<version>/`, `tunnel/agent/current.json`. Tests pass. Commit.

### Task 4: When PocketMC checks

**Files:** `AppSettings`, settings codec, `VoxelPortCard`, its view model, coordinator, composition.
**Produces:** `AppSettings.VoxelPortAutoUpdate` (default true).

- [ ] Tests: the setting survives save and load; the card saves it and shows the installed version.
- [ ] Check at startup and once a day when on, in the background. All PocketMC tests pass. Commit.

### Task 5: Real keys and a build to try

- [ ] Generate the two keys, embed the public halves, build the agent, make a signed channel locally.
- [ ] Prove it: PocketMC's updater installs that exact signed release from a local copy of the channel.
