# VoxelPort as an agent plus a web dashboard: design

## Why

The owner wants VoxelPort to work as playit.gg does, and then to retire the desktop and terminal apps.

## How a person uses it

1. Install the agent on Windows or Linux and run it. It shows a claim link.
2. Open the link, sign in with Discord (joining the Discord server, as now), name the agent and approve it.
3. On web.voxelport.in, create a tunnel: name, type, local address and port, region, enabled.
4. The agent notices within seconds, connects it, and the dashboard shows its address, state and logs.

## Goals

- The above, with the same tunnel types, limits, supporter rule and refused ports as PocketMC's custom tunnels.
- The agent runs in the background and starts with the computer (Windows service, systemd).
- A small local screen (terminal) showing the claim link, tunnels and logs.
- Dashboard: tunnels (create, edit, enable, delete), agents (rename, remove), custom address, own-domain record.

## Not goals

- Managing Minecraft servers. Relay changes. Paid plans. Games needing the same port outside as inside.

## Approaches considered

| Approach | Good | Bad |
|---|---|---|
| **Accounts service stores tunnels; agent asks for its list (chosen)** | Like playit; reuses accounts, Discord sign-in and the dashboard host | New tables and API on a live service |
| Agent's own local web page | No server work | Only usable on that computer; not like playit |
| A separate new API service | Isolates risk | A second login, database and deployment to look after |

## Pieces, built and released in this order

1. **Accounts source into a repository.** It exists only on the server today. Nothing else starts until it does.
2. **Accounts API:** claim an agent (code, approve, exchange for an agent key); agent asks for its tunnels (long poll) and
   reports state, address and log lines; dashboard creates and changes tunnels. Supporter rule and refused ports are
   enforced here too.
3. **Agent 2.0:** `claim`, `run` (background), the local screen, service install. The commands PocketMC uses today stay
   (protocol 1), so PocketMC keeps working.
4. **Dashboard** pages on web.voxelport.in.
5. **PocketMC:** unchanged at first; later it can claim the same agent.
6. **Retire** the desktop and terminal apps: website and announcement first, then stop releases. Their downloads and
   update files stay so installed apps keep working.

## Security

- Claim codes are single use, expire in 10 minutes, and need a signed-in approval.
- Agent keys are stored hashed on the server, can be revoked from the dashboard, and only reach their own tunnels.
- Log lines are cleaned of player addresses before leaving the computer.
- The relay still cannot tell what a tunnel carries; the rules are enforced by the service, the agent and the terms.

## Limits

4 custom tunnels per account to start. An address appears after the agent has connected once.

## How it is checked

API tests against the real schema; agent tests with a stand-in service and a local relay; a browser test of the
dashboard; one real run on Windows and on Linux before any announcement.

## Left to the builder

Table names, endpoint paths, screen layout.
