// Releasing the agent. Host apps only run a version whose manifest is signed with one of the two keys they know.
//
//   node tools/release.mjs keygen                 once: makes the keys, prints the public halves to embed in host apps
//   node tools/release.mjs build <exe> [--key f]  hashes and signs <exe> into dist/ (the version is the program's own)
//
// The private keys stay in ~/.voxelport-agent-signing, never in a repository or on a server. Keep spare.pem offline.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

export const CHANNEL = 'https://cli.voxelport.in/agent/v1';
const KEYS = path.join(os.homedir(), '.voxelport-agent-signing');

/** Makes the key in use and the spare. Returns their public halves (base64, SubjectPublicKeyInfo). */
export function keygen(dir = KEYS) {
  const files = ['current.pem', 'spare.pem'].map((f) => path.join(dir, f));
  if (files.some((f) => fs.existsSync(f))) throw new Error(`There are already keys in ${dir}. They are never overwritten.`);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const publics = files.map((file) => {
    const { publicKey, privateKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
    fs.writeFileSync(file, privateKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600, flag: 'wx' });
    return publicKey.export({ type: 'spki', format: 'der' }).toString('base64');
  });
  fs.writeFileSync(path.join(dir, 'public.json'), JSON.stringify(publics, null, 2) + '\n');
  return publics;
}

/** The manifest for one program file, and its signature over exactly those bytes. */
export function sign(exe, version, url, keyFile) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`"${version}" is not a version like 1.2.3.`);
  if (!url.startsWith('https://')) throw new Error('The download address must be https.');
  const program = fs.readFileSync(exe);
  const manifest = Buffer.from(JSON.stringify({ version, protocol: 1, url, sha256: crypto.createHash('sha256').update(program).digest('hex'), size: program.length }));
  return { manifest, signature: crypto.sign('sha256', manifest, fs.readFileSync(keyFile, 'utf8')) };
}

function build(exe, keyFile) {
  const hello = JSON.parse(execFileSync(exe, ['version'], { encoding: 'utf8' }).split('\n')[0]);
  const url = `${CHANNEL}/${hello.version}/voxelport-agent.exe`;
  const { manifest, signature } = sign(exe, hello.version, url, keyFile);
  const dist = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'dist', 'v1');
  fs.mkdirSync(path.join(dist, hello.version), { recursive: true });
  fs.copyFileSync(exe, path.join(dist, hello.version, 'voxelport-agent.exe'));
  fs.writeFileSync(path.join(dist, 'stable.json'), manifest);
  fs.writeFileSync(path.join(dist, 'stable.json.sig'), signature);
  console.log(`dist/v1 holds ${hello.version}: ${manifest}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const [command, ...rest] = process.argv.slice(2);
  if (command === 'keygen') {
    console.log(`Public keys (embed both in host apps):\n${keygen().join('\n')}\nPrivate keys are in ${KEYS}. Move spare.pem somewhere offline.`);
  } else if (command === 'build' && rest[0]) {
    const at = rest.indexOf('--key');
    build(path.resolve(rest[0]), at >= 0 ? rest[at + 1] : path.join(KEYS, 'current.pem'));
  } else {
    console.error('usage: node tools/release.mjs keygen | build <voxelport-agent.exe> [--key <file>]');
    process.exit(1);
  }
}
