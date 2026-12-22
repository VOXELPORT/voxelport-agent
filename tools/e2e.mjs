// End to end: real relay + stand-in accounts + a fake game server + `voxelport-agent tunnel`.
import { spawn } from 'node:child_process';
import net from 'node:net';
import dgram from 'node:dgram';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [bin, relayBin, fake] = process.argv.slice(2);
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'vpshare-'));
const kids = [];
const run = (cmd, args, env = {}) => { const c = spawn(cmd, args, { env: { ...process.env, ...env } }); kids.push(c); return c; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`); if (!ok) failed++; };

run(relayBin, ['-listen', '127.0.0.1:2599', '-min-port', '26900', '-max-port', '26920', '-allow-anonymous']).stderr.on('data', () => {});
run('node', [fake, '8799']);
net.createServer((s) => s.on('data', (d) => s.write(Buffer.concat([Buffer.from('game:'), d]))).on('error', () => {})).listen(25999, '127.0.0.1');
const udp = dgram.createSocket('udp4'); udp.on('message', (m, r) => udp.send(Buffer.concat([Buffer.from('udp:'), m]), r.port, r.address)); udp.bind(25999, '127.0.0.1');
await sleep(800);

function tunnel(args) {
  const c = run(bin, ['--data', data, 'tunnel', ...args], { VOXELPORT_ACCOUNTS_URL: 'http://127.0.0.1:8799', VOXELPORT_RELAY_URL: 'ws://127.0.0.1:2599' });
  c.events = []; let buf = '';
  c.stdout.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { c.events.push(JSON.parse(buf.slice(0, i))); buf = buf.slice(i + 1); } });
  c.stderr.on('data', (d) => console.log('stderr:', String(d).trim()));
  c.exit = new Promise((r) => c.on('exit', r));
  c.wait = async (pred, ms = 40000) => { for (let t = 0; t < ms; t += 100) { const e = c.events.find(pred); if (e) return e; await sleep(100); } console.log('seen:', JSON.stringify(c.events)); return null; };
  return c;
}
const portOf = (e) => Number(e.address.split(':').pop());
const varint = (n) => { const o = []; do { let b = n & 0x7f; n >>>= 7; if (n) b |= 0x80; o.push(b); } while (n); return Buffer.from(o); };
const host = Buffer.from('play.voxelport.in');
const body = Buffer.concat([varint(0), varint(767), varint(host.length), host, Buffer.from([0x63, 0xdd]), varint(1)]);
const handshake = Buffer.concat([varint(body.length), body]); // a Java server-list request
const magic = Buffer.from('00ffff00fefefefefdfdfdfd12345678', 'hex');
const raknet = Buffer.concat([Buffer.from([1]), Buffer.alloc(8), magic, Buffer.alloc(8)]); // a Bedrock ping
const tcp = (port) => new Promise((res) => { let got = ''; const s = net.connect(port, '127.0.0.1', () => s.write(Buffer.concat([handshake, Buffer.from('hello')]))); s.on('data', (d) => { got += String(d); if (got.startsWith('game:') && got.includes('hello')) { res('game:hello'); s.destroy(); } }); s.on('error', (e) => res(e.code)); setTimeout(() => res(got ? 'partial' : 'timeout'), 6000); });
const ping = (port) => new Promise((res) => { const s = dgram.createSocket('udp4'); s.on('message', (m) => { res(m.subarray(0, 4).toString() === 'udp:' && m.includes(magic) ? 'udp:bed' : 'wrong'); s.close(); }); s.send(raknet, port, '127.0.0.1'); setTimeout(() => res('timeout'), 6000); });

// 1. a new install must sign in; the address is pasted back, as on a machine with no browser
const a = tunnel(['--server', 'alpha', '--port', '25999']);
const signIn = await a.wait((e) => e.event === 'sign_in');
check(!!signIn, 'asks for sign-in first');
check(!a.events.some((e) => e.event === 'online'), 'nothing is public before sign-in');
const redirect = (await fetch(signIn.url, { redirect: 'manual' })).headers.get('location');
a.stdin.write(redirect + '\n');
const online = await a.wait((e) => e.event === 'online');
check(!!online, `goes online after the pasted address (${online?.address})`);
check((await tcp(portOf(online))) === 'game:hello', 'a player reaches the local server through the relay');

// 2. a second server: no new sign-in, its own address, both stay up
const b = tunnel(['--server', 'beta', '--port', '25999', '--bedrock-server']);
const second = await b.wait((e) => e.event === 'online');
check(!!second && !b.events.some((e) => e.event === 'sign_in'), 'second server needs no second sign-in');
check(second && portOf(second) !== portOf(online), `each server has its own address (${second?.address})`);
check((await tcp(portOf(online))) === 'game:hello', 'the first one is still connected');
check((await ping(portOf(second))) === 'udp:bed', 'Bedrock (UDP) traffic gets through');

// 3. stopping
a.stdin.write('stop\n');
check((await a.exit) === 0 && a.events.at(-1).state === 'stopped', '"stop" ends it cleanly');
await sleep(500);
check((await tcp(portOf(online))) !== 'game:hello', 'the address stops working afterwards');
b.stdin.end();
check((await Promise.race([b.exit, sleep(10000).then(() => 'still running')])) === 0, 'closing stdin (the other program died) ends it');

// 4. the same server comes back on the same address
const again = tunnel(['--server', 'alpha', '--port', '25999']);
const back = await again.wait((e) => e.event === 'online');
check(back?.address === online.address, `same address next time (${back?.address})`);
again.stdin.end(); await again.exit;

// 6. account commands, on a fresh install
const fresh = fs.mkdtempSync(path.join(os.tmpdir(), "vpacct-"));
const account = (what) => { const c = run(bin, ["--data", fresh, "account", what], { VOXELPORT_ACCOUNTS_URL: "http://127.0.0.1:8799" }); c.events = []; let buf = ""; c.stdout.on("data", (d) => { buf += d; let i; while ((i = buf.indexOf(String.fromCharCode(10))) >= 0) { c.events.push(JSON.parse(buf.slice(0, i))); buf = buf.slice(i + 1); } }); c.exit = new Promise((r) => c.on("exit", r)); return c; };
let s1 = account("status"); await s1.exit;
check(s1.events.at(-1)?.signed_in === false && s1.events.at(-1)?.allowed === false, "status: not signed in");
const s2 = account("sign-in"); let url; for (let i = 0; i < 200 && !url; i++) { url = s2.events.find((e) => e.event === "sign_in")?.url; await sleep(100); }
await fetch(url); await s2.exit;
check(s2.events.at(-1)?.allowed === true && s2.events.at(-1)?.name === "E2E Player", "sign-in: signed in and allowed");
const s3 = account("sign-out"); await s3.exit;
check(s3.events.at(-1)?.signed_in === false, "sign-out: signed out");
fs.rmSync(fresh, { recursive: true, force: true });

// 7. a chosen region decides which public host the address is on
for (const [id, host] of [["eu", "play-eu.voxelport.in"], ["la", "play-la.voxelport.in"], ["in", "play.voxelport.in"]]) {
  const r = tunnel(["--server", "region-" + id, "--port", "25999", "--region", id]);
  const o = await r.wait((e) => e.event === "online");
  check(o?.address.startsWith(host + ":"), "region " + id + " gives " + o?.address);
  r.stdin.end(); await r.exit;
}

// 5. bad options are reported the same way
const bad = tunnel(['--server', '../x', '--port', '25999']);
check((await bad.exit) !== 0 && bad.events.some((e) => e.event === 'error'), 'a bad server name is refused with an error line');

kids.forEach((c) => c.kill());
fs.rmSync(data, { recursive: true, force: true });
console.log(failed ? `${failed} FAILED` : 'all passed');
process.exit(failed ? 1 : 0);
