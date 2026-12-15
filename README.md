<div align="center">

<img src="https://voxelport.in/logo.png" width="100" alt="VoxelPort" />

# VoxelPort Agent

**A public address for a Minecraft server you already run. No port forwarding.**

[![Website](https://img.shields.io/badge/Website-voxelport.in-5FAE3B?style=flat-square)](https://voxelport.in)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=flat-square)](https://discord.gg/JAUfmey2fP)
[![License: MIT](https://img.shields.io/badge/License-MIT-5FAE3B?style=flat-square)](https://github.com/VOXELPORT/voxelport-agent/blob/main/LICENSE)

<a href="https://cli.voxelport.in/agent/">Downloads and help</a> · <a href="https://web.voxelport.in/agent.html">Web dashboard</a> · <a href="https://discord.gg/JAUfmey2fP">Discord</a>

</div>

A small program that gives a Minecraft server on your computer a public address through VoxelPort, for apps such as PocketMC to run. It does not manage servers. Use it on its own with the web dashboard, or from a host app. Windows and Linux.

## Features

- Sign in with Discord once, as in the VoxelPort apps.
- Java, and Bedrock through Geyser.
- Simple Voice Chat and custom addresses (supporter perks).

## Install

```powershell
irm https://cli.voxelport.in/agent/install.ps1 | iex      # Windows (PowerShell)
```

```bash
curl -fsSL https://cli.voxelport.in/agent/install.sh | sh  # Linux (x86-64 or ARM64)
```

## On its own

```
voxelport-agent            link this computer (once), then run the tunnels you make on web.voxelport.in
voxelport-agent install    also start it with the computer
voxelport-agent status | unlink | uninstall
```

## In a host app

Host apps talk to it with one JSON object per line. See [the design](docs/superpowers/specs/2026-11-29-voxelport-agent-design.md).

## For developers

```bash
cargo test
cargo build --release
```

The tunnel and account code is `voxelport-core` from [VoxelPort-App](https://github.com/VOXELPORT/VoxelPort-App).

Related: [VoxelPort-App](https://github.com/VOXELPORT/VoxelPort-App) · [relay](https://github.com/VOXELPORT/relay) · [Voxelport-cli](https://github.com/VOXELPORT/Voxelport-cli)

---

<div align="center">
<sub>Not affiliated with Mojang or Microsoft. Minecraft is a trademark of Mojang AB.<br />Made by <a href="https://github.com/trazhub">trazhub</a> · <a href="https://voxelport.in">voxelport.in</a></sub>
</div>
