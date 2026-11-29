// End to end: forwarding a game that is not Minecraft over TCP, UDP and both, against a local relay.
import { spawn } from 'node:child_process';
import net from 'node:net';
import dgram from 'node:dgram';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [bin, relayBin, fake] = process.argv.slice(2);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'vpcustom-'));
const env = { ...process.env, VOXELPORT_ACCOUNTS_URL: 'http://127.0.0.1:8797', VOXELPORT_RELAY_URL: 'ws://127.0.0.1:2597', FAKE_RANK: 'supporter' };
const kids = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`); if (!ok) failed++; };
function cli(args) {
  const c = spawn(bin, ['--data', data, ...args], { env });
  kids.push(c);
  c.events = []; let buf = '';
  c.stdout.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf(String.fromCharCode(10))) >= 0) { c.events.push(JSON.parse(buf.slice(0, i))); buf = buf.slice(i + 1); } });
  c.stderr.on('data', () => {});
  c.exit = new Promise((r) => c.on('exit', r));
  c.wait = async (pred, ms = 40000) => { for (let t = 0; t < ms; t += 100) { const e = c.events.find(pred); if (e) return e; await sleep(100); } console.log('seen:', JSON.stringify(c.events)); return null; };
  return c;
}
const relay = spawn(relayBin, ['-listen', '127.0.0.1:2597', '-min-port', '26970', '-max-port', '26990']); relay.stderr.on('data', () => {}); kids.push(relay);
kids.push(spawn('node', [fake, '8797'], { env }));
net.createServer((s) => s.on('data', (d) => s.write(Buffer.concat([Buffer.from('tcp:'), d]))).on('error', () => {})).listen(27999, '127.0.0.1');
const udp = dgram.createSocket('udp4'); udp.on('message', (m, r) => udp.send(Buffer.concat([Buffer.from('udp:'), m]), r.port, r.address)); udp.bind(27999, '127.0.0.1');
await sleep(900);

const sign = cli(['account', 'sign-in']);
await fetch((await sign.wait((e) => e.event === 'sign_in')).url);
await sign.exit;
check(sign.events.at(-1)?.rank === 'supporter', 'the account reports its rank');

const tcp = (port) => new Promise((res) => { const s = net.connect(port, '127.0.0.1', () => s.write('hi')); s.once('data', (d) => { res(String(d)); s.destroy(); }); s.on('error', (e) => res(e.code)); s.on('close', () => res('closed')); setTimeout(() => res('timeout'), 5000); });
const ping = (port) => new Promise((res) => { const s = dgram.createSocket('udp4'); s.on('message', (m) => { res(String(m)); s.close(); }); s.send('hi', port, '127.0.0.1'); setTimeout(() => res('timeout'), 4000); });

for (const [protocol, wantTcp, wantUdp] of [['tcp', true, false], ['udp', false, true], ['both', true, true]]) {
  const t = cli(['tunnel', '--server', 'custom-' + protocol, '--port', '27999', '--protocol', protocol, '--region', 'in']);
  const online = await t.wait((e) => e.event === 'online');
  const port = Number(online?.address.split(':').pop());
  await sleep(500);
  const a = await tcp(port), b = await ping(port);
  check((a === 'tcp:hi') === wantTcp, `${protocol}: TCP ${wantTcp ? 'forwarded' : 'not forwarded'} (${a})`);
  check((b === 'udp:hi') === wantUdp, `${protocol}: UDP ${wantUdp ? 'forwarded' : 'not forwarded'} (${b})`);
  t.stdin.end(); await t.exit;
}
kids.forEach((c) => c.kill());
fs.rmSync(data, { recursive: true, force: true });
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
