# Custom tunnels in PocketMC: design

## Why

PocketMC's owner wants VoxelPort to work like playit.gg there: create tunnels for any port, see them, and read their
logs. VoxelPort chose to allow any game, for supporters only.

## Goals

- Create, enable, disable and delete tunnels for a local port, TCP, UDP or both, in a chosen region.
- Console logs for all VoxelPort tunnels.
- Custom domains: `name.voxelport.in`, and the user's own domain.
- Minecraft sharing stays free and unchanged.

## Not goals

- A web API like playit's. The tunnel list lives on the user's PC.
- Relay or accounts service changes.
- Games that need the same port outside as inside.

## Approaches considered

| Approach | Good | Bad |
|---|---|---|
| **Tunnels saved by PocketMC, run by the agent (chosen)** | No server work; ships quickly | The list does not follow the user to another PC |
| Tunnels stored on VoxelPort's servers, like playit | Same list everywhere | New API, database and dashboard |

## Create Tunnel

Name; type (Minecraft Java, Minecraft Bedrock, Custom TCP, Custom UDP, Custom TCP and UDP); local port; region;
enable immediately. Saved tunnels start again when PocketMC starts if enabled. Each keeps its own identity, so its
address stays the same. At most 4 saved tunnels.

## Who may use custom types

Accounts whose rank is Supporter or Supporter Plus, as the accounts service reports it. The app enforces this. The relay
cannot: it carries bytes and cannot tell which game they are, so a modified client could always forward anything.
If the rank cannot be checked, custom tunnels do not start; Minecraft ones do.

## Ports the app refuses for custom types

21, 22, 23, 25, 110, 135, 137-139, 143, 445, 1433, 1521, 3306, 3389, 5432, 5900-5901, 5985-5986, 6379, 9200, 11211, 27017.

## Custom domain

- `name.voxelport.in`: as for servers, one per PC, on the tunnel or server that has "use my VoxelPort perks".
  It removes the port for Minecraft; other games still need the port.
- Own domain: the app shows the DNS record to add and a Copy button. Minecraft Java: SRV `_minecraft._tcp.<domain>`
  to the relay host and port. Others: CNAME to the relay host, players add the port. The app says that the port can
  change if the tunnel is unused for a long time.

## Console logs

One window, timestamped, filtered by tunnel, with Copy and Clear; the last 1000 lines, in memory only. Player IP
addresses and sign-in links are removed.

## Relay limits that apply

A player connection must send data within 30 seconds. UDP packets up to 2048 bytes, 8 sessions per player IP.

## Agent 1.0.1

- `tunnel --protocol tcp|udp|both` (default: as today). With `udp`, nothing is forwarded over TCP.
- `account status` also reports `rank`.
Both are additions within protocol 1, delivered through the signed channel.

## Before release

The terms, privacy page and website say Minecraft only. New wording, approved by the owner, goes live first.

## How it is checked

Agent tests and a local-relay run for TCP, UDP and both; PocketMC tests for the saved list, the supporter rule, the
refused ports, the DNS records and log cleaning; one real game server tried by hand.
