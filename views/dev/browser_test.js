/* The broker's own tests (C-32, D-67, D-72, TH-9): `node --test views/dev/browser_test.js`.
 * Node's built-in runner and assert only. Each case makes its own broker folder of mode 0700 and passes it as D. */
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const net = require('node:net');
const { spawn, spawnSync } = require('node:child_process');

const BROWSER = path.join(__dirname, 'browser.js');
const IS_MAC = process.platform === 'darwin';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const cleanups = [];
test.after(() => { for (const f of cleanups.reverse()) { try { f(); } catch (e) { /* gone */ } } });

function tmp(prefix) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  cleanups.push(() => fs.rmSync(d, { recursive: true, force: true }));
  return d;
}
/** A fresh broker folder of mode 0700 inside a scratch folder of its own. */
function brokerFolder() {
  const parent = tmp('bf-bt-');
  const d = path.join(parent, 'b');
  fs.mkdirSync(d, { mode: 0o700 });
  fs.chmodSync(d, 0o700);
  return d;
}
const PAGE = `<!doctype html><title>t</title><button id="b">go</button>
<script>
window.__ev = [];
window.addEventListener('focus', function () { window.__ev.push('focus'); });
window.addEventListener('blur', function () { window.__ev.push('blur'); });
document.addEventListener('keydown', function (e) { window.__ev.push('key:' + e.key); });
</script>`;
const SCRIPT = `
const frames = await new Promise(res => { const t = []; requestAnimationFrame(() => { t.push(1); requestAnimationFrame(() => { t.push(2); res(t.length); }); }); });
window.dispatchEvent(new Event('focus'));
window.dispatchEvent(new Event('blur'));
document.getElementById('b').focus();
await window.bfKey('Enter');
return {
  frames, events: window.__ev, init: window.__init,
  dark: matchMedia('(prefers-color-scheme: dark)').matches, reduce: matchMedia('(prefers-reduced-motion: reduce)').matches,
  hash: location.hash,
};`;
const INIT = 'window.__init = "set-by-init";';

function pageFile() {
  const d = tmp('bf-bp-');
  const p = path.join(d, 'p.html');
  fs.writeFileSync(p, PAGE);
  return p;
}
function req(page, extra) {
  return Object.assign({ page, width: 800, height: 600, scheme: 'dark', motion: 'reduce', hash: '#frag', script: SCRIPT, init: INIT, timeout_ms: 120000 }, extra || {});
}

const brokers = [];
function startBroker(D) {
  const child = spawn(process.execPath, [BROWSER, '--serve', D], { stdio: ['ignore', 'ignore', 'pipe'] });
  let err = '';
  child.stderr.on('data', d => { err += d; });
  const b = { child, D, exited: new Promise(res => child.on('exit', (c, s) => res({ code: c, signal: s }))), err: () => err };
  brokers.push(b);
  return b;
}
test.after(() => { for (const b of brokers) { try { b.child.kill('SIGKILL'); } catch (e) { /* gone */ } } });

async function untilTrue(fn, ms, what) {
  const end = Date.now() + ms;
  while (Date.now() < end) { if (fn()) return; await sleep(50); }
  assert.fail('not within ' + ms + ' ms: ' + what);
}
async function ready(b) {
  await untilTrue(() => fs.existsSync(path.join(b.D, 'sock')), 100000, 'the broker listens (' + b.err() + ')');
}
/** One request over a socket: the lines read until the broker closes it. */
function ask(D, r) {
  return new Promise((resolve, reject) => {
    const s = net.connect(path.join(D, 'sock'));
    let buf = '';
    s.setEncoding('utf8');
    s.on('connect', () => s.write(JSON.stringify(r) + '\n'));
    s.on('data', d => { buf += d; });
    s.on('error', reject);
    s.on('close', () => resolve(buf.split('\n').filter(Boolean).map(l => JSON.parse(l))));
  });
}
async function runOne(D, r) {
  const lines = await ask(D, r);
  assert.deepStrictEqual(lines[0], { queued: true }, JSON.stringify(lines));
  assert.strictEqual(lines.length, 2);
  assert.ok(!lines[1].error, lines[1].error);
  return lines[1];
}
const alive = pid => { try { process.kill(pid, 0); return true; } catch (e) { return false; } };
const pidOf = f => parseInt(fs.readFileSync(f, 'utf8'), 10);
const state = D => JSON.parse(fs.readFileSync(path.join(D, 'state.json'), 'utf8'));
async function gone(D, pids, ms) {
  await untilTrue(() => pids.every(p => !alive(p)) && !fs.existsSync(path.join(D, 'sock')) && !fs.existsSync(path.join(D, 'profile')), ms, 'no process, sock or profile of ' + D);
}
function pids(D) { return [pidOf(path.join(D, 'broker.pid')), pidOf(path.join(D, 'chrome.pid'))]; }

test('8 requests from 2 clients at once give one Chrome start and 8 runs', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  const batch = () => Promise.all([1, 2, 3, 4].map(() => runOne(D, req(page))));
  const all = await Promise.all([batch(), batch()]);
  assert.strictEqual(all.flat().length, 8);
  const s = state(D);
  assert.strictEqual(s.chrome_starts, 1);
  assert.strictEqual(s.runs, 8);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('a value written to localStorage in one run is absent in the next', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  const first = await runOne(D, req(page, { script: 'const before = localStorage.getItem("k"); localStorage.setItem("k", "v"); return { before, after: localStorage.getItem("k") };' }));
  assert.deepStrictEqual(first.result, { before: null, after: 'v' }, JSON.stringify(first));
  const second = await runOne(D, req(page, { script: 'return { before: localStorage.getItem("k") };' }));
  assert.deepStrictEqual(second.result, { before: null });
  b.child.kill('SIGTERM');
  await b.exited;
});

test('6 runs at once equal the same 6 one at a time with --page', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  const files = tmp('bf-bs-');
  fs.writeFileSync(path.join(files, 's.js'), SCRIPT);
  fs.writeFileSync(path.join(files, 'i.js'), INIT);
  const strip = o => { const c = Object.assign({}, o); delete c.browser_kind; return c; };
  const together = await Promise.all([1, 2, 3, 4, 5, 6].map(() => runOne(D, req(page))));
  const one = () => {
    const r = spawnSync(process.execPath, [BROWSER, '--page', page, '--width', '800', '--height', '600', '--scheme', 'dark', '--motion', 'reduce',
      '--hash', '#frag', '--script', path.join(files, 's.js'), '--init', path.join(files, 'i.js')], { encoding: 'utf8' });
    assert.strictEqual(r.status, 0, r.stderr);
    return JSON.parse(r.stdout);
  };
  const alone = [1, 2, 3, 4, 5, 6].map(one);
  const want = strip(alone[0]);
  assert.deepStrictEqual(want.result.events, ['focus', 'blur', 'key:Enter'], JSON.stringify(want));
  assert.strictEqual(want.result.frames, 2);
  assert.strictEqual(want.result.init, 'set-by-init');
  assert.strictEqual(want.result.dark, true);
  assert.strictEqual(want.result.reduce, true);
  assert.strictEqual(want.result.hash, '#frag');
  assert.deepStrictEqual(want.errors, []);
  for (const a of alone) assert.deepStrictEqual(strip(a), want);
  for (const t of together) assert.deepStrictEqual(strip(t), want);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('after one run and nothing more, the idle exit leaves no process, sock or profile', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  await runOne(D, req(pageFile()));
  const p = pids(D);
  await gone(D, p, 20000);
  assert.deepStrictEqual(await b.exited, { code: 0, signal: null });
  assert.ok(!fs.existsSync(path.join(D, 'broker.pid')));
});

test('after SIGTERM no process, sock or profile is left', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  await runOne(D, req(pageFile()));
  const p = pids(D);
  b.child.kill('SIGTERM');
  await gone(D, p, 20000);
  await b.exited;
  assert.ok(!fs.existsSync(path.join(D, 'broker.log')), 'a broker with no failure removes its log');
});

test('a live broker.pid in the folder is a hung broker: it is killed and the new broker serves', async () => {
  const D = brokerFolder();
  const hung = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { detached: true, stdio: 'ignore' });
  cleanups.push(() => { try { process.kill(-hung.pid, 'SIGKILL'); } catch (e) { /* gone */ } });
  fs.writeFileSync(path.join(D, 'broker.pid'), hung.pid + '\n');
  const b = startBroker(D);
  await ready(b);
  assert.ok(!alive(hung.pid), 'the hung broker is dead');
  assert.strictEqual(pidOf(path.join(D, 'broker.pid')), b.child.pid);
  const r = await runOne(D, req(pageFile()));
  assert.deepStrictEqual(r.errors, []);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('the prune removes whole sibling folders of 24 hours and more with no live broker, and nothing else', async () => {
  const shared = path.join(tmp('bf-bsh-'), 'bf-pages-' + process.getuid());
  fs.mkdirSync(shared, { mode: 0o700 });
  const mk = (name, ageH, pid) => {
    const d = path.join(shared, name);
    fs.mkdirSync(d, { mode: 0o700 });
    fs.writeFileSync(path.join(d, 'start.lock'), '');
    if (pid) fs.writeFileSync(path.join(d, 'broker.pid'), pid + '\n');
    const t = new Date(Date.now() - ageH * 3600 * 1000);
    fs.utimesSync(d, t, t);
    return d;
  };
  const old = mk('old', 30), fresh = mk('fresh', 1), oldLive = mk('old-live', 30, process.pid);
  const D = path.join(shared, 'mine');
  fs.mkdirSync(D, { mode: 0o700 });
  const b = startBroker(D);
  await ready(b);
  assert.ok(!fs.existsSync(old), 'the old folder is removed');
  assert.ok(fs.existsSync(fresh));
  assert.ok(fs.existsSync(oldLive), 'a folder with a live broker stays');
  b.child.kill('SIGTERM');
  await b.exited;
});

test('Chrome crashes: runs in flight name the exit, the next request restarts it, and the 4th stop ends the broker', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  const killChrome = async () => {
    const c = pidOf(path.join(D, 'chrome.pid'));
    process.kill(c, 'SIGKILL');
    await untilTrue(() => !alive(c), 20000, 'Chrome is dead');
  };
  const hang = ask(D, req(page, { script: 'await new Promise(() => {});' }));
  await untilTrue(() => state(D).runs === 1, 20000, 'the run started');
  await sleep(300);
  await killChrome();
  const lines = await hang;
  assert.match(lines[1].error, /Chrome stopped during the run/);
  assert.match(lines[1].error, /signal SIGKILL/);
  for (let i = 0; i < 3; i++) {
    const r = await runOne(D, req(page));
    assert.deepStrictEqual(r.errors, []);
    assert.strictEqual(state(D).chrome_starts, i + 2);
    if (i < 2) await killChrome();
  }
  await killChrome();
  const last = await ask(D, req(page));
  assert.match(last[1].error, /broker stops/);
  assert.strictEqual((await b.exited).code, 2);
  assert.ok(fs.existsSync(path.join(D, 'broker.log')), 'a broker with a failure keeps its log');
});

test('a timeout names the queue wait, the run time and the load', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const lines = await ask(D, req(pageFile(), { script: 'await new Promise(() => {});', timeout_ms: 1500 }));
  assert.match(lines[1].error, /longer than 1500 ms \(waited \d+ ms in the queue, ran \d+ ms, load average /);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('a client that half-closes after its request still reads queued and the result', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const lines = await new Promise((resolve, reject) => {
    const s = net.connect({ path: path.join(D, 'sock'), allowHalfOpen: true });
    let buf = '';
    s.setEncoding('utf8');
    s.on('connect', () => { s.write(JSON.stringify(req(pageFile())) + '\n'); s.end(); });
    s.on('data', d => { buf += d; });
    s.on('error', reject);
    s.on('end', () => { s.destroy(); resolve(buf.split('\n').filter(Boolean).map(l => JSON.parse(l))); });
  });
  assert.deepStrictEqual(lines[0], { queued: true });
  assert.strictEqual(lines.length, 2);
  assert.ok(!lines[1].error, lines[1].error);
  assert.deepStrictEqual(lines[1].result.events, ['focus', 'blur', 'key:Enter']);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('a client that went away before the answer leaves the broker serving and its slot free', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  await new Promise(res => {
    const s = net.connect(path.join(D, 'sock'));
    s.on('connect', () => s.write(JSON.stringify(req(page, { script: 'await new Promise(() => {});', timeout_ms: 1500 })) + '\n'));
    s.on('data', () => { s.destroy(); res(); });
  });
  const rs = await Promise.all([1, 2, 3, 4, 5, 6].map(() => runOne(D, req(page, { timeout_ms: 20000 }))));
  assert.strictEqual(rs.length, 6);
  b.child.kill('SIGTERM');
  await b.exited;
});

test('after SIGKILL no process lives, and the next broker clears the old files and leaves none after its idle exit', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const page = pageFile();
  await runOne(D, req(page));
  const old = pids(D);
  b.child.kill('SIGKILL');
  await b.exited;
  await untilTrue(() => old.every(p => !alive(p)), 20000, 'no process after a kill');
  assert.ok(fs.existsSync(path.join(D, 'sock')), 'the kill left the sock');
  assert.ok(fs.existsSync(path.join(D, 'profile')), 'the kill left the profile');
  const b2 = startBroker(D);
  await untilTrue(() => fs.existsSync(path.join(D, 'broker.pid')) && pidOf(path.join(D, 'broker.pid')) === b2.child.pid, 20000, 'the new broker writes its pid');
  await ready(b2);
  const r = await runOne(D, req(page));
  assert.deepStrictEqual(r.errors, []);
  assert.strictEqual(state(D).chrome_starts, 1);
  const p2 = pids(D);
  await gone(D, p2, 20000);
});

test('a request to a broker that exits answers no queued', async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const lines = await new Promise((resolve, reject) => {
    const s = net.connect(path.join(D, 'sock'));
    let buf = '';
    s.setEncoding('utf8');
    s.on('data', d => { buf += d; });
    s.on('error', reject);
    s.on('close', () => resolve(buf));
    s.on('connect', async () => {
      b.child.kill('SIGTERM');
      await untilTrue(() => !fs.existsSync(path.join(D, 'sock')), 20000, 'the broker started to stop');
      s.write(JSON.stringify(req(pageFile())) + '\n');
    });
  });
  assert.ok(!lines.includes('queued'), lines);
  await b.exited;
});

test('a folder of mode 0755 is refused', async () => {
  const parent = tmp('bf-bm-');
  const D = path.join(parent, 'b');
  fs.mkdirSync(D);
  fs.chmodSync(D, 0o755);
  const b = startBroker(D);
  const e = await b.exited;
  assert.strictEqual(e.code, 2);
  assert.match(b.err(), /0700/);
  assert.ok(!fs.existsSync(path.join(D, 'sock')));
});

test("Chrome's arguments, as the broker records them, hold no DevTools port", async () => {
  const D = brokerFolder();
  const b = startBroker(D);
  await ready(b);
  const log = fs.readFileSync(path.join(D, 'broker.log'), 'utf8');
  const line = log.split('\n').find(l => l.includes('chrome args: '));
  assert.ok(line, log);
  assert.ok(!line.includes('--remote-debugging-port'));
  assert.ok(!line.includes('--remote-debugging-address'));
  assert.ok(line.includes('--remote-debugging-pipe'));
  b.child.kill('SIGTERM');
  await b.exited;
});

test('--which with no shell exits 2 on macOS naming the install command', { skip: !IS_MAC }, () => {
  const home = tmp('bf-home-');
  const empty = tmp('bf-path-');
  const env = Object.assign({}, process.env, { HOME: home, PATH: empty });
  delete env.BF_CHROME;
  const r = spawnSync(process.execPath, [BROWSER, '--which'], { encoding: 'utf8', env });
  assert.strictEqual(r.status, 2);
  assert.match(r.stderr, /npx @puppeteer\/browsers install chrome-headless-shell@stable --path ~\/\.cache\/bf/);
});

test('a --page run given the path of a program inside an .app bundle runs in the shell on macOS', { skip: !IS_MAC }, () => {
  const r = spawnSync(process.execPath, [BROWSER, '--page', pageFile(), '--chrome', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'], { encoding: 'utf8' });
  assert.strictEqual(r.status, 0, r.stderr);
  assert.strictEqual(JSON.parse(r.stdout).browser_kind, 'headless-shell');
  assert.match(r.stderr, /\.app bundle/);
});
