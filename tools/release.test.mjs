import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { keygen, sign } from './release.mjs';

const folder = () => fs.mkdtempSync(path.join(os.tmpdir(), 'vp-release-'));
const publicKey = (base64) => crypto.createPublicKey({ key: Buffer.from(base64, 'base64'), format: 'der', type: 'spki' });

test('a signed manifest verifies, and a changed one does not', () => {
  const dir = folder();
  const keys = keygen(path.join(dir, 'keys'));
  const exe = path.join(dir, 'a.exe');
  fs.writeFileSync(exe, 'program');
  const { manifest, signature } = sign(exe, '1.2.3', 'https://cli.voxelport.in/agent/v1/1.2.3/voxelport-agent.exe', path.join(dir, 'keys', 'current.pem'));

  assert.deepEqual(JSON.parse(manifest), {
    version: '1.2.3', protocol: 1,
    url: 'https://cli.voxelport.in/agent/v1/1.2.3/voxelport-agent.exe',
    sha256: crypto.createHash('sha256').update('program').digest('hex'), size: 7,
  });
  assert.ok(crypto.verify('sha256', manifest, publicKey(keys[0]), signature));
  assert.ok(!crypto.verify('sha256', manifest, publicKey(keys[1]), signature), 'the spare key did not sign it');
  const changed = Buffer.from(manifest);
  changed[changed.length - 2] ^= 1;
  assert.ok(!crypto.verify('sha256', changed, publicKey(keys[0]), signature));
});

test('keys are never overwritten', () => {
  const dir = path.join(folder(), 'keys');
  keygen(dir);
  const before = fs.readFileSync(path.join(dir, 'current.pem'), 'utf8');
  assert.throws(() => keygen(dir), /already/);
  assert.equal(fs.readFileSync(path.join(dir, 'current.pem'), 'utf8'), before);
});

test('only a plain version and an https address are signed', () => {
  const dir = folder();
  keygen(path.join(dir, 'keys'));
  const exe = path.join(dir, 'a.exe');
  fs.writeFileSync(exe, 'x');
  const key = path.join(dir, 'keys', 'current.pem');
  assert.throws(() => sign(exe, '1.2', 'https://cli.voxelport.in/a', key), /version/);
  assert.throws(() => sign(exe, '1.2.3', 'http://cli.voxelport.in/a', key), /https/);
});
