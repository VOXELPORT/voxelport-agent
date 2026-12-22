// End to end: the real accounts service (voxelport-accounts), a local relay and `voxelport-agent run`.
//   node tools/web.mjs <agent> <relay> <path to voxelport-accounts>
import { spawn } from 'node:child_process';
import net from 'node:net';
import dgram from 'node:dgram';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [bin, relayBin, accounts] = process.argv.slice(2);
const { setup } = await import(pathToFileURL(path.resolve(accounts, 'tests/helpers.js')).href);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`); if (!ok) failed++; };
const until = async (fn, ms = 40000) => { for (let t = 0; t < ms; t += 200) { const v = await fn(); if (v) return v; await sleep(200); } return null; };

const relay = spawn(relayBin, ['-listen', '127.0.0.1:2596', '-min-port', '26995', '-max-port', '27015', '-allow-anonymous']);
relay.stderr.on('data', () => {});
net.createServer((s) => s.on('data', (d) => s.write(Buffer.concat([Buffer.from('tcp:'), d]))).on('error', () => {})).listen(28999, '127.0.0.1');
const echo = dgram.createSocket('udp4'); echo.on('message', (m, r) => echo.send(Buffer.concat([Buffer.from('udp:'), m]), r.port, r.address)); echo.bind(28999, '127.0.0.1');

const t = await setup({ appOptions: { agentPollMs: 5000 } });
const owner = await t.signup();
t.app.db.prepare('INSERT INTO discord_identities (discord_id, user_id, created_at, member) VALUES (?,?,?,1)').run('d1', owner.id, t.now());
t.app.db.prepare("INSERT INTO grants (user_id, plan_id, created_at) VALUES (?, 'plus', ?)").run(owner.id, t.now());

const data = fs.mkdtempSync(path.join(os.tmpdir(), 'vpweb-'));
const agent = spawn(bin, ['run', '--data', data], { env: { ...process.env, VOXELPORT_ACCOUNTS_URL: t.base, VOXELPORT_RELAY_URL: 'ws://127.0.0.1:2596' } });
let output = ''; agent.stdout.on('data', (d) => { output += d; }); agent.stderr.on('data', (d) => { output += d; });
const exited = new Promise((r) => agent.on('exit', r));

const code = await until(() => output.match(/check the code is ([A-Z0-9]{10})/)?.[1]);
check(!!code, 'the agent shows a linking code');
check((await owner.c.post('/api/web/claim', { code, name: 'Test PC', approve: true })).status === 200, 'it is approved on the website');
const linked = await until(async () => (await owner.c.get('/api/web/agents')).json.agents.find((a) => a.online));
check(!!linked, 'the website shows the agent online');
check(fs.statSync(path.join(data, 'agent-key')).mode % 0o100 === 0, 'the key file is readable by its owner only');

const tunnels = async () => (await owner.c.get('/api/web/tunnels')).json.tunnels;
const body = (over) => ({ agentId: linked.id, name: 'Game', type: 'both', localIp: '127.0.0.1', localPort: 28999, region: 'in', enabled: true, ...over });
const made = await owner.c.post('/api/web/tunnels', body());
check(made.status === 200, 'a tunnel is created on the website');
const online = await until(async () => (await tunnels()).find((x) => x.address));
check(!!online, `the agent connects it and reports its address (${online?.address})`);
const port = () => Number(online.address.split(':').pop());
const varint = (n) => { const o = []; do { let b = n & 0x7f; n >>>= 7; if (n) b |= 0x80; o.push(b); } while (n); return Buffer.from(o); };
const host = Buffer.from('play.voxelport.in');
const hello = Buffer.concat([varint(0), varint(767), varint(host.length), host, Buffer.from([0x63, 0xdd]), varint(1)]);
const handshake = Buffer.concat([varint(hello.length), hello]); // a Java server-list request
const magic = Buffer.from('00ffff00fefefefefdfdfdfd12345678', 'hex');
const raknet = Buffer.concat([Buffer.from([1]), Buffer.alloc(8), magic, Buffer.alloc(8)]); // a Bedrock ping
const tcp = (p) => new Promise((res) => { let got = ''; const s = net.connect(p, '127.0.0.1', () => s.write(Buffer.concat([handshake, Buffer.from('hi')]))); s.on('data', (d) => { got += String(d); if (got.startsWith('tcp:') && got.includes('hi')) { res('tcp:hi'); s.destroy(); } }); s.on('error', (e) => res(e.code)); s.on('close', () => res('closed')); setTimeout(() => res('timeout'), 4000); });
const udp = (p) => new Promise((res) => { const s = dgram.createSocket('udp4'); s.on('message', (m) => { res(m.subarray(0, 4).toString() === 'udp:' && m.includes(magic) ? 'udp:hi' : 'wrong'); s.close(); }); s.send(raknet, p, '127.0.0.1'); setTimeout(() => res('timeout'), 4000); });
await sleep(500);
check((await tcp(port())) === 'tcp:hi', 'TCP reaches the program on this computer');
check((await udp(port())) === 'udp:hi', 'UDP does too');
const logs = await until(async () => { const l = (await owner.c.get(`/api/web/tunnels/${online.id}/logs`)).json.lines.map((x) => x.line).join('\n'); return /Player/.test(l) ? l : null; });
check(!!logs && !/203\.|127\.0\.0\.1:\d+ connected from/.test(logs), 'its log shows on the website');
check(!!logs && !/from \d+\.\d+\.\d+\.\d+/.test(logs), 'without player addresses');

await owner.c.call('PUT', `/api/web/tunnels/${online.id}`, body({ enabled: false }));
check(!!(await until(async () => (await tunnels())[0].state === 'off')), 'disabled on the website, it stops');
check((await tcp(port())) !== 'tcp:hi', 'and the address no longer works');
await owner.c.call('PUT', `/api/web/tunnels/${online.id}`, body());
const again = await until(async () => (await tunnels()).find((x) => x.address));
check(again?.address === online.address, `enabled again it keeps its address (${again?.address})`);
await owner.c.del(`/api/web/tunnels/${online.id}`);
await sleep(7000);
check((await tcp(port())) !== 'tcp:hi', 'deleted, it stops');

await owner.c.del(`/api/web/agents/${linked.id}`);
const code2 = await Promise.race([exited, sleep(20000).then(() => 'still running')]);
check(code2 !== 'still running' && !fs.existsSync(path.join(data, 'agent-key')), 'removed on the website, the agent stops and forgets its key');

agent.kill(); relay.kill(); await t.close();
fs.rmSync(data, { recursive: true, force: true });
if (failed) console.log(output.split('\n').slice(-25).join('\n'));
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
