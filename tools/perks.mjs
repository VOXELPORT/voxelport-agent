// End to end for perks: Geyser's public port and launch arguments, voice chat and rank, against a local relay.
import { spawn } from 'node:child_process';
import net from 'node:net';
import dgram from 'node:dgram';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';

const [bin, relayBin, fake] = process.argv.slice(2);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'vpperk-'));
const relayData = fs.mkdtempSync(path.join(os.tmpdir(), 'vprelay-'));
const env = { ...process.env, VOXELPORT_ACCOUNTS_URL: 'http://127.0.0.1:8798', VOXELPORT_RELAY_URL: 'ws://127.0.0.1:2598' };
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

kids.push(spawn('node', [fake, '8798'], { env }));
await sleep(700);
// sign in first, so the main identity exists; then tell the relay it is Supporter+
const sign = cli(['account', 'sign-in']);
await fetch((await sign.wait((e) => e.event === 'sign_in')).url);
await sign.exit;
const saved = fs.readFileSync(path.join(data, 'device-token.json'), 'utf8').match(/vp_[A-Za-z0-9_-]{10,}/)?.[0];
check(!!saved, 'the main identity is on disk');
const id = crypto.createHash('sha256').update(saved ?? '').digest('hex');
fs.writeFileSync(path.join(relayData, 'ranks.json'), JSON.stringify({ [id.slice(0, 12)]: 'supporter_plus' }));
const relay = spawn(relayBin, ['-listen', '127.0.0.1:2598', '-min-port', '26930', '-max-port', '26960', '-data-dir', relayData]);
let relayLog = ''; relay.stderr.on('data', (d) => { relayLog += d; }); kids.push(relay);
await sleep(900);

net.createServer((s) => s.on('error', () => {})).listen(25998, '127.0.0.1');
const udp = (port, tag) => { const s = dgram.createSocket('udp4'); s.on('message', (m, r) => s.send(Buffer.concat([Buffer.from(tag), m]), r.port, r.address)); s.bind(port, '127.0.0.1'); };
udp(19199, 'bed:'); udp(24499, 'voice:');
const ping = (port) => new Promise((res) => { const s = dgram.createSocket('udp4'); s.on('message', (m) => { res(String(m)); s.close(); }); s.send('x', port, '127.0.0.1'); setTimeout(() => res('timeout'), 6000); });

const before = cli(['launch-args', '--server', 'geyser', '--port', '25998', '--bedrock-port', '19199', '--primary']);
await before.exit;
const first = before.events.at(-1)?.args ?? [];
check(first.includes('-DgeyserUdpPort=19199') && !first.some((a) => a.includes('Advertise')), 'before sharing: listen settings, no public address yet');

const share = cli(['tunnel', '--server', 'geyser', '--port', '25998', '--bedrock-port', '19199', '--voice-port', '24499', '--primary', '--region', 'in']);
const online = await share.wait((e) => e.event === 'online' && e.bedrock);
check(!!online, `Geyser gets its own public port (${online?.bedrock?.port}), Java ${online?.address}`);
check(online && (await ping(online.bedrock.port)) === 'bed:x', 'Bedrock traffic reaches Geyser');
const rank = await share.wait((e) => e.event === 'rank' && e.rank === 'supporter_plus');
check(!!rank, 'the relay recognises the Supporter+ rank on the account identity');
const voice = await share.wait((e) => e.event === 'voice' && e.voice);
check(!!voice, `voice chat gets a port (${voice?.voice?.port})`);
check(voice && (await ping(voice.voice.port)) === 'voice:x', 'voice traffic reaches Simple Voice Chat');
share.stdin.write('claim traztest\n');
const named = await share.wait((e) => e.event === 'name' || e.event === 'error', 20000);
console.log('      claim answer from the local relay:', JSON.stringify(named));
share.stdin.end(); await share.exit;

const after = cli(['launch-args', '--server', 'geyser', '--port', '25998', '--bedrock-port', '19199', '--primary']);
await after.exit;
check((after.events.at(-1)?.args ?? []).includes(`-DgeyserAdvertiseAddresses=play.voxelport.in:${online?.bedrock?.port}`), 'after sharing: Geyser is told the public address');

// a server with its own identity gets no perks
const other = cli(['tunnel', '--server', 'plain', '--port', '25998', '--voice-port', '24499', '--region', 'in']);
const plain = await other.wait((e) => e.event === 'online');
await sleep(2500);
check(!!plain && !other.events.some((e) => e.event === 'voice' && e.voice), 'a second identity gets no voice port');
other.stdin.end(); await other.exit;

kids.forEach((c) => c.kill());
fs.rmSync(data, { recursive: true, force: true }); fs.rmSync(relayData, { recursive: true, force: true });
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
