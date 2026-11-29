# VoxelPort agent

A small program that gives a Minecraft server on your computer a public address through VoxelPort, for apps such as
PocketMC to run. It does not manage servers.

- Sign-in with Discord, once, as in the VoxelPort apps.
- Java, Bedrock through Geyser, Simple Voice Chat and custom addresses (the last two are supporter perks).
- Host apps talk to it with one JSON object per line. See [the design](docs/superpowers/specs/2026-11-29-voxelport-agent-design.md).

```
cargo test
cargo build --release
```

The tunnel and account code is `voxelport-core` from [VoxelPort-App](https://github.com/VOXELPORT/VoxelPort-App).
MIT licensed.
