#!/usr/bin/env node
/* Draw pages in a local headless Chrome and print what happened, as JSON. Test tool only (C-32, D-67, D-72, TH-9).
 *
 *   node views/dev/browser.js --which
 *   node views/dev/browser.js --page FILE.html [--chrome PATH] [--width 1280] [--height 800] [--scheme light|dark]
 *                             [--script FILE.js] [--init FILE.js] [--timeout MS] [--hash #FRAGMENT] [--motion reduce|no-preference] [--touch] [--metrics]
 *   node views/dev/browser.js --serve D      (the broker: one Chrome for every page run of a checkout)
 *
 * Which browser (D-67): `--chrome` or BF_CHROME, else chrome-headless-shell on PATH, below ~/.cache/bf/chrome-headless-shell/
 * and ~/.cache/puppeteer/chrome-headless-shell/ (highest version first), then, on Linux only, the full Chrome or Chromium.
 * On macOS only the headless shell is ever started: a program inside an .app bundle is replaced by the shell found.
 *
 * Chrome is started by its path with an argument list and no shell, with `--remote-debugging-pipe` (commands on descriptor 3,
 * answers on descriptor 4, each message ended by a NUL byte) and a profile folder this script owns. No DevTools port is opened.
 * Every request that leaves the page is blocked and its address reported; only file:, data:, blob: and about: addresses pass.
 *
 * One run: a browser context, a target and a flattened session of its own, disposed however the run ends. The test script is the
 * body of an async function run in the page after load; it may call `await window.bfKey('Enter')` (real key input on the focused
 * element), and, in a run with --touch, `await window.bfSwipe(x1, y1, x2, y2)` (a real one-finger touch swipe through the
 * compositor, with the page emulated as a touch phone; the finger rests before it lifts, so no fling follows). The output is one JSON object: errors, blocked, width, height, scheme, result, scroll, focused, browser_kind; with --metrics (the page form only), also thread_cpu_ms, the processor time of the page's main thread
 * from DevTools Performance.getMetrics (ThreadTime), read once after the test script.
 * Exit 0 with the JSON; exit 2 with a reason on stderr when no run could be made. Node standard library only. */
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const net = require('net');
const { spawn } = require('child_process');

const INSTALL = 'npx @puppeteer/browsers install chrome-headless-shell@stable --path ~/.cache/bf';
const IS_MAC = process.platform === 'darwin';
const IS_LINUX = process.platform === 'linux';

function arg(name, dflt) {
  const i = process.argv.indexOf('--' + name);
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : dflt;
}
function has(name) { return process.argv.includes('--' + name); }

// ---- which browser ----

function isFile(p) { try { return fs.statSync(p).isFile(); } catch (e) { return false; } }
function isDir(p) { try { return fs.statSync(p).isDirectory(); } catch (e) { return false; } }
function kindOf(p) { return /headless-shell/.test(path.basename(p)) ? 'headless-shell' : 'chrome'; }
function inApp(p) { return /\.app(\/|$)/.test(p); }

function versionKey(name) {
  const m = /(\d+(?:\.\d+)+)/.exec(name);
  return m ? m[1].split('.').map(Number) : [];
}
function cmpDesc(a, b) {
  const x = versionKey(a), y = versionKey(b);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (y[i] || 0) - (x[i] || 0);
    if (d) return d;
  }
  return a < b ? 1 : a > b ? -1 : 0;
}
function findShellBelow(root) {
  if (!isDir(root)) return null;
  const versions = fs.readdirSync(root).filter(n => isDir(path.join(root, n))).sort(cmpDesc);
  for (const v of versions) {
    const stack = [[path.join(root, v), 0]];
    while (stack.length) {
      const [dir, depth] = stack.shift();
      let names = [];
      try { names = fs.readdirSync(dir); } catch (e) { continue; }
      for (const n of names) {
        const p = path.join(dir, n);
        if (n === 'chrome-headless-shell' && isFile(p)) return p;
      }
      if (depth < 3) for (const n of names) { const p = path.join(dir, n); if (isDir(p)) stack.push([p, depth + 1]); }
    }
  }
  return null;
}
function searchPlaces() {
  const home = process.env.HOME || os.homedir();
  return [
    'chrome-headless-shell on PATH',
    path.join(home, '.cache/bf/chrome-headless-shell/'),
    path.join(home, '.cache/puppeteer/chrome-headless-shell/'),
  ];
}
function searchBrowser() {
  for (const dir of (process.env.PATH || '').split(path.delimiter)) {
    if (!dir) continue;
    const p = path.join(dir, 'chrome-headless-shell');
    if (isFile(p)) return { path: p, kind: 'headless-shell' };
  }
  const home = process.env.HOME || os.homedir();
  for (const root of [path.join(home, '.cache/bf/chrome-headless-shell'), path.join(home, '.cache/puppeteer/chrome-headless-shell')]) {
    const p = findShellBelow(root);
    if (p) return { path: p, kind: 'headless-shell' };
  }
  if (IS_LINUX) {
    for (const f of ['/usr/bin/google-chrome', '/usr/bin/google-chrome-stable', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/snap/bin/chromium', '/opt/google/chrome/chrome']) {
      if (isFile(f)) return { path: f, kind: 'chrome' };
    }
    for (const dir of (process.env.PATH || '').split(path.delimiter)) {
      if (!dir) continue;
      for (const n of ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser', 'chrome']) {
        const p = path.join(dir, n);
        if (isFile(p)) return { path: p, kind: 'chrome' };
      }
    }
  }
  return null;
}
function noBrowserReason() {
  return 'no chrome-headless-shell was found' + (IS_LINUX ? ' (nor a Chrome or Chromium)' : '') +
    '; searched: ' + searchPlaces().join(', ') + (IS_LINUX ? ', and the usual Chrome and Chromium places' : '') +
    '. Install it once with: ' + INSTALL;
}
/** The browser to start: the given path when it may be used, else the search; throws with the reason when none. */
function resolveBrowser(given) {
  const wanted = given || process.env.BF_CHROME || '';
  if (wanted && !(IS_MAC && inApp(wanted))) return { path: wanted, kind: kindOf(wanted) };
  const found = searchBrowser();
  if (wanted) {
    if (!found) throw new Error(noBrowserReason());
    process.stderr.write('browser.js: ' + wanted + ' is a program inside an .app bundle, which is never started on macOS; using ' + found.path + '\n');
  }
  if (!found) throw new Error(noBrowserReason());
  return found;
}

// ---- DevTools over the pipe ----

class Cdp {
  constructor(out, inp) {
    this.out = out; this.next = 1; this.waiting = new Map(); this.sessions = new Map(); this.closed = false;
    this.buf = Buffer.alloc(0); this.onclose = [];
    inp.on('data', d => {
      this.buf = Buffer.concat([this.buf, d]);
      let i;
      while ((i = this.buf.indexOf(0)) >= 0) {
        const text = this.buf.subarray(0, i).toString('utf8');
        this.buf = this.buf.subarray(i + 1);
        if (text) { try { this.dispatch(JSON.parse(text)); } catch (e) { /* ignore a broken message */ } }
      }
    });
    const gone = () => this.close();
    inp.on('close', gone); inp.on('end', gone); inp.on('error', gone); out.on('error', gone);
  }
  close() {
    if (this.closed) return;
    this.closed = true;
    this.onclose.forEach(f => f());
    // name Chrome's exit and the last lines of its error output once they are known
    Promise.resolve(this.why ? this.why() : '').then(why => {
      this.reason = 'Chrome stopped during the run' + (why ? ': ' + why : '');
      const err = new Error(this.reason);
      for (const { rej } of this.waiting.values()) rej(err);
      this.waiting.clear();
    });
  }
  dispatch(m) {
    if (m.id && this.waiting.has(m.id)) {
      const { res, rej } = this.waiting.get(m.id); this.waiting.delete(m.id);
      if (m.error) rej(new Error(m.error.message)); else res(m.result || {});
    } else if (m.method) {
      const h = this.sessions.get(m.sessionId || '');
      if (h) h(m.method, m.params || {});
    }
  }
  send(method, params, sessionId) {
    return new Promise((res, rej) => {
      if (this.closed) return rej(new Error(this.reason || 'Chrome stopped during the run'));
      const id = this.next++;
      this.waiting.set(id, { res, rej });
      const msg = { id, method, params: params || {} };
      if (sessionId) msg.sessionId = sessionId;
      try { this.out.write(JSON.stringify(msg) + '\0'); } catch (e) { this.waiting.delete(id); rej(e); }
    });
  }
}

function chromeArgs(kind, profile) {
  const args = [];
  if (kind === 'chrome') args.push('--headless=new');
  args.push(
    '--remote-debugging-pipe', '--user-data-dir=' + profile, '--no-first-run', '--no-default-browser-check', '--disable-extensions',
    '--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-default-apps',
    '--disable-breakpad', '--metrics-recording-only', '--mute-audio', '--hide-scrollbars=false',
    // Chrome's own sandbox cannot start inside the check sandbox; the page is a local file with every outside request blocked.
    '--no-sandbox', 'about:blank');
  return args;
}

/** Start Chrome over the pipe and wait for Browser.getVersion. Resolves {child, cdp, args}; throws with the reason. */
async function launchChrome(browser, profile, onExit) {
  fs.mkdirSync(profile, { recursive: true, mode: 0o700 });
  const args = chromeArgs(browser.kind, profile);
  let child;
  try {
    child = spawn(browser.path, args, { shell: false, detached: true, stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
  } catch (e) { throw new Error('Chrome did not start: ' + e.message); }
  let errText = '';
  child.stderr.on('data', d => { if (errText.length < 4000) errText += d; });
  let exited = null;
  const exitedP = new Promise(res => {
    child.on('error', e => { exited = 'Chrome did not start: ' + e.message; res(); });
    child.on('exit', (c, s) => { exited = 'Chrome stopped (' + (c !== null ? 'code ' + c : 'signal ' + s) + '), its last error output: ' + (errText.trim().slice(-500) || 'none'); res(); });
  });
  child.on('exit', () => { if (onExit) onExit(exited); });
  const cdp = new Cdp(child.stdio[3], child.stdio[4]);
  cdp.why = async () => { await Promise.race([exitedP, new Promise(r => setTimeout(r, 1500))]); return exited || 'its pipe closed'; };
  cdp.sessions.set('', () => {});
  let timer;
  const timeout = new Promise((_, rej) => { timer = setTimeout(() => rej(new Error('Chrome did not answer Browser.getVersion in 90 seconds')), 90000); });
  try {
    await Promise.race([cdp.send('Browser.getVersion'), timeout, exitedP.then(() => { throw new Error(exited); })]);
  } catch (e) {
    killChrome({ child });
    throw e;
  } finally { clearTimeout(timer); }
  return { child, cdp, args, exitedP };
}
function killChrome(c) {
  if (!c || !c.child || !c.child.pid) return;
  try { process.kill(-c.child.pid, 'SIGKILL'); } catch (e) { try { c.child.kill('SIGKILL'); } catch (e2) { /* gone */ } }
}

// ---- one page run ----

const MEASURE = `(() => {
  const de = document.documentElement, b = document.body;
  const f = document.activeElement;
  const desc = e => e && e !== document.body && e !== de ? {
    tag: e.tagName.toLowerCase(), id: e.id || '', class: typeof e.className === 'string' ? e.className : '',
    text: (e.textContent || '').trim().slice(0, 80), label: e.getAttribute('aria-label') || '',
  } : null;
  return {
    scroll: {
      innerWidth: window.innerWidth, innerHeight: window.innerHeight, clientWidth: de.clientWidth,
      scrollWidth: Math.max(de.scrollWidth, b ? b.scrollWidth : 0), scrollHeight: de.scrollHeight,
      scrollX: window.scrollX, scrollY: window.scrollY,
    },
    focused: desc(f),
  };
})()`;

const KEY_CODES = { Enter: 13, ' ': 32, Tab: 9, ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Escape: 27 };

/** req: {page, width, height, scheme, motion, hash, script, init, timeout_ms}; script and init are the texts. */
async function runPage(cdp, kind, req, opts) {
  opts = opts || {};
  const width = Number(req.width) || 1280, height = Number(req.height) || 800;
  const scheme = req.scheme || 'light', motion = req.motion || 'no-preference';
  if (scheme !== 'light' && scheme !== 'dark') throw new Error('the colour scheme is light or dark, not ' + scheme);
  if (motion !== 'reduce' && motion !== 'no-preference') throw new Error('the motion is reduce or no-preference, not ' + motion);
  if (!req.page || !fs.existsSync(req.page)) throw new Error('the page file does not exist: ' + req.page);
  const timeoutMs = Number(req.timeout_ms) || 60000;
  const startedAt = Date.now();
  let deadlineTimer;
  const deadline = new Promise((_, rej) => {
    deadlineTimer = setTimeout(() => rej(new Error('the page run took longer than ' + timeoutMs + ' ms (waited ' + (opts.queuedMs || 0) +
      ' ms in the queue, ran ' + (Date.now() - startedAt) + ' ms, load average ' + os.loadavg().map(x => x.toFixed(2)).join(' ') + ')')), timeoutMs);
  });
  deadline.catch(() => {});
  const aborted = opts.aborted || new Promise(() => {});
  const within = p => Promise.race([p, deadline, aborted]);

  let contextId = null, targetId = null, sessionId = null;
  try {
    contextId = (await within(cdp.send('Target.createBrowserContext'))).browserContextId;
    targetId = (await within(cdp.send('Target.createTarget', { url: 'about:blank', browserContextId: contextId, width, height }))).targetId;
    sessionId = (await within(cdp.send('Target.attachToTarget', { targetId, flatten: true }))).sessionId;
    const send = (m, p) => cdp.send(m, p, sessionId);

    const errors = [], blocked = [];
    let armed = false, loadedRes;
    const loaded = new Promise(res => { loadedRes = res; });
    cdp.sessions.set(sessionId, (method, p) => {
      if (method === 'Runtime.exceptionThrown') {
        const d = p.exceptionDetails || {};
        errors.push(((d.exception && (d.exception.description || d.exception.value)) || d.text || 'script error') + (d.lineNumber !== undefined ? ' (line ' + (d.lineNumber + 1) + ')' : ''));
      } else if (method === 'Runtime.consoleAPICalled' && p.type === 'error') {
        errors.push('console.error: ' + (p.args || []).map(a => a.value !== undefined ? a.value : a.description || a.type).join(' '));
      } else if (method === 'Log.entryAdded' && p.entry.level === 'error' && p.entry.source !== 'network') {
        errors.push('log: ' + p.entry.text);
      } else if (method === 'Runtime.bindingCalled' && p.name === 'bfKey') {
        const k = p.payload, code = k === ' ' ? 'Space' : k;
        const base = { key: k, code, windowsVirtualKeyCode: KEY_CODES[k] || 0 };
        const text = k === 'Enter' ? '\r' : k === ' ' ? ' ' : '';
        const done = () => send('Runtime.evaluate', { expression: 'window.__bfKeyDone && window.__bfKeyDone()' });
        (async () => {
          await send('Input.dispatchKeyEvent', Object.assign({ type: text ? 'keyDown' : 'rawKeyDown', text }, base));
          await send('Input.dispatchKeyEvent', Object.assign({ type: 'keyUp' }, base));
          await done();
        })().catch(e => {
          errors.push('bfKey ' + k + ': ' + (e && e.message ? e.message : String(e)));
          done().catch(() => {});
        });
      } else if (method === 'Runtime.bindingCalled' && p.name === 'bfSwipe') {
        const done = () => send('Runtime.evaluate', { expression: 'window.__bfSwipeDone && window.__bfSwipeDone()' });
        (async () => {
          const [x1, y1, x2, y2] = JSON.parse(p.payload).map(Number), steps = 12;
          const at = i => ({ x: x1 + (x2 - x1) * i / steps, y: y1 + (y2 - y1) * i / steps });
          await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [at(0)] });
          for (let i = 1; i <= steps; i++) {
            await send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [at(i)] });
            await send('Runtime.evaluate', { expression: 'new Promise(r => requestAnimationFrame(() => r()))', awaitPromise: true });
          }
          // The finger rests before it lifts, so the swipe leaves no fling running: a fling still alive in the
          // compositor would swallow the next swipe, and how long it lives differs from one machine to the next.
          await new Promise(r => setTimeout(r, 120));
          await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
          await done();
        })().catch(e => {
          errors.push('bfSwipe: ' + (e && e.message ? e.message : String(e)));
          done().catch(() => {});
        });
      } else if (method === 'Page.loadEventFired') {
        if (armed) loadedRes();
      } else if (method === 'Fetch.requestPaused') {
        const url = p.request.url;
        if (/^(file:|data:|blob:|about:)/i.test(url)) send('Fetch.continueRequest', { requestId: p.requestId }).catch(() => {});
        else {
          blocked.push(url);
          send('Fetch.failRequest', { requestId: p.requestId, errorReason: 'BlockedByClient' }).catch(() => {});
        }
      }
    });

    await within(send('Page.enable'));
    await within(send('Runtime.enable'));
    await within(send('Log.enable'));
    await within(send('Network.enable'));
    await within(send('Network.setCacheDisabled', { cacheDisabled: true }));
    await within(send('Fetch.enable', { patterns: [{ urlPattern: '*' }] }));
    // a page in a headless Chrome is not the focused one: without this its focus and blur events never fire
    await within(send('Emulation.setFocusEmulationEnabled', { enabled: true }));
    await within(send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }, { name: 'prefers-reduced-motion', value: motion }] }));
    await within(send('Runtime.addBinding', { name: 'bfKey' }));
    await within(send('Page.addScriptToEvaluateOnNewDocument', { source: "window.bfKey = (function (raw) { return function (k) { return new Promise(function (r) { window.__bfKeyDone = r; raw(k); }); }; })(window.bfKey);" }));
    if (req.touch) {
      await within(send('Runtime.addBinding', { name: 'bfSwipe' }));
      await within(send('Page.addScriptToEvaluateOnNewDocument', { source: "window.bfSwipe = (function (raw) { return function (x1, y1, x2, y2) { return new Promise(function (r) { window.__bfSwipeDone = r; raw(JSON.stringify([x1, y1, x2, y2])); }); }; })(window.bfSwipe);" }));
      await within(send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }));
    }
    if (req.init) await within(send('Page.addScriptToEvaluateOnNewDocument', { source: req.init }));
    await within(send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: !!req.touch }));
    const pageUrl = 'file://' + path.resolve(req.page).split(path.sep).map(encodeURIComponent).join('/') + (req.hash || '');
    if (req.metrics) await within(send('Performance.enable'));
    armed = true;
    await within(send('Page.navigate', { url: pageUrl }));
    await within(loaded);
    // let the page's own start-up and any blocked request settle; this only adds time
    await within(send('Runtime.evaluate', {
      expression: 'new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 150))))', awaitPromise: true,
    }));

    let result = null;
    if (req.script) {
      const r = await within(send('Runtime.evaluate', {
        expression: '(async () => {\n' + req.script + '\n})()', awaitPromise: true, returnByValue: true, userGesture: true,
      }));
      if (r.exceptionDetails) {
        const d = r.exceptionDetails;
        errors.push('test script: ' + ((d.exception && (d.exception.description || d.exception.value)) || d.text));
      } else result = r.result.value === undefined ? null : r.result.value;
      await within(send('Runtime.evaluate', { expression: 'new Promise(r => requestAnimationFrame(() => setTimeout(r, 50)))', awaitPromise: true }));
    }
    const m = await within(send('Runtime.evaluate', { expression: MEASURE, returnByValue: true }));
    const out = Object.assign({ errors, blocked, width, height, scheme, result }, m.result.value, { browser_kind: kind });
    if (req.metrics) {
      // One reading, after the test script: a renderer swap during the load would split two readings across processes.
      const r = await within(send('Performance.getMetrics'));
      const t = (r.metrics || []).find(x => x.name === 'ThreadTime');
      if (!t) throw new Error('Chrome gave no ThreadTime metric');
      if (typeof t.value !== 'number' || !Number.isFinite(t.value) || t.value < 0) throw new Error('Chrome gave a ThreadTime that is not a finite number of seconds, not below zero: ' + t.value);
      out.thread_cpu_ms = t.value * 1000;
    }
    return out;
  } finally {
    clearTimeout(deadlineTimer);
    if (sessionId) cdp.sessions.delete(sessionId);
    const quiet = p => Promise.race([p.catch(() => {}), new Promise(r => setTimeout(r, 5000).unref())]);
    if (targetId) await quiet(cdp.send('Target.closeTarget', { targetId }));
    if (contextId) await quiet(cdp.send('Target.disposeBrowserContext', { browserContextId: contextId }));
  }
}

// ---- --page: one run in a private Chrome ----

async function pagePrivate() {
  const browser = resolveBrowser(arg('chrome'));
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'bf-chrome-'));
  let chrome = null;
  const cleanup = () => {
    killChrome(chrome);
    try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 3 }); } catch (e) { /* best effort */ }
  };
  process.on('exit', cleanup);
  for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(s, () => { cleanup(); process.exit(2); });
  try {
    const scriptFile = arg('script'), initFile = arg('init');
    const req = {
      page: arg('page'), width: parseInt(arg('width', '1280'), 10), height: parseInt(arg('height', '800'), 10),
      scheme: arg('scheme', 'light'), motion: arg('motion', 'no-preference'), hash: arg('hash', ''), touch: has('touch'), metrics: has('metrics'),
      script: scriptFile ? fs.readFileSync(scriptFile, 'utf8') : '', init: initFile ? fs.readFileSync(initFile, 'utf8') : '',
      timeout_ms: parseInt(arg('timeout', '180000'), 10),
    };
    chrome = await launchChrome(browser, path.join(profile, 'p'));
    const out = await runPage(chrome.cdp, browser.kind, req);
    process.stdout.write(JSON.stringify(out) + '\n');
    cleanup();
    process.exit(0);
  } catch (e) {
    process.stderr.write((e && e.message || String(e)) + '\n');
    cleanup();
    process.exit(2);
  }
}

// ---- --serve D: the broker (D-72) ----

const IDLE_MS = 15000, MAX_RUNS = 6;

function alive(pid) {
  if (!(pid > 0)) return false;
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; }
}
function readPid(f) {
  try { return parseInt(fs.readFileSync(f, 'utf8').trim(), 10); } catch (e) { return 0; }
}
function rmq(p) { try { fs.rmSync(p, { recursive: true, force: true, maxRetries: 3 }); } catch (e) { /* best effort */ } }
function killPid(pid) {
  if (!(pid > 0) || pid === process.pid) return;
  try { process.kill(-pid, 'SIGKILL'); } catch (e) { /* not a group */ }
  try { process.kill(pid, 'SIGKILL'); } catch (e) { /* gone */ }
}
const FILES = ['sock', 'broker.pid', 'chrome.pid', 'state.json'];

async function serve(D) {
  D = path.resolve(D);
  const fail = msg => { process.stderr.write(msg + '\n'); process.exit(2); };
  try {
    if (!fs.existsSync(D)) fs.mkdirSync(D, { recursive: true, mode: 0o700 });
    const st = fs.lstatSync(D);
    if (!st.isDirectory() || st.isSymbolicLink()) fail('the broker folder ' + D + ' is not a folder');
    if (st.uid !== process.getuid()) fail('the broker folder ' + D + ' belongs to another user; use a folder of your own with mode 0700');
    if ((st.mode & 0o077) !== 0) fail('the broker folder ' + D + ' has mode ' + (st.mode & 0o777).toString(8) + '; it must be 0700 (chmod 700 it)');
  } catch (e) { fail('the broker folder ' + D + ' cannot be used: ' + e.message); }

  const f = n => path.join(D, n);
  const log = line => { try { fs.appendFileSync(f('broker.log'), new Date().toISOString() + ' ' + line + '\n'); } catch (e) { /* no log */ } };

  // A broker starts only when the client found the socket refusing, so a live broker.pid here names a hung broker:
  // kill its process group (its Chrome ends with the pipe), then remove what it left.
  const other = readPid(f('broker.pid'));
  if (other && other !== process.pid && alive(other)) {
    killPid(other);
    for (let i = 0; i < 100 && alive(other); i++) await new Promise(r => setTimeout(r, 20));
  }
  for (const n of FILES) rmq(f(n));
  rmq(f('profile'));
  // in the shared folder bf-pages-<uid>/, every sibling folder not changed for 24 hours with no live broker is removed
  try {
    const parent = path.dirname(D);
    if (path.basename(parent) === 'bf-pages-' + process.getuid()) {
      for (const n of fs.readdirSync(parent)) {
        const sib = path.join(parent, n);
        if (sib === D) continue;
        const ss = fs.lstatSync(sib);
        if (!ss.isDirectory() || ss.uid !== process.getuid()) continue;
        if (Date.now() - ss.mtimeMs <= 24 * 3600 * 1000 || alive(readPid(path.join(sib, 'broker.pid')))) continue;
        rmq(sib);
      }
    }
  } catch (e) { /* best effort */ }

  let browser;
  try { browser = resolveBrowser(arg('chrome')); } catch (e) { fail(e.message); }
  fs.writeFileSync(f('broker.pid'), String(process.pid) + '\n', { mode: 0o600 });

  const state = { chrome_starts: 0, runs: 0, browser_kind: browser.kind };
  const saveState = () => {
    try { fs.writeFileSync(f('state.json.tmp'), JSON.stringify(state) + '\n', { mode: 0o600 }); fs.renameSync(f('state.json.tmp'), f('state.json')); } catch (e) { /* folder is going */ }
  };

  const MAX_RESTARTS = 3;
  let chrome = null, exiting = false, starting = null, server = null, restarts = 0, lastStop = '', failed = false;

  /** Start Chrome; resolves with it, or rejects with the reason. A start counts in chrome_starts. */
  function startChrome() {
    rmq(f('profile'));
    state.chrome_starts++;
    let inst = null;
    return launchChrome(browser, f('profile'), why => {
      if (exiting || !inst || chrome !== inst) return;
      lastStop = why || 'Chrome stopped';
      failed = true;
      log(lastStop);
      chrome = null;
    }).then(c => {
      inst = c; chrome = c;
      fs.writeFileSync(f('chrome.pid'), String(c.child.pid) + '\n', { mode: 0o600 });
      log('Chrome started pid ' + c.child.pid + ' kind ' + browser.kind);
      log('chrome args: ' + JSON.stringify([browser.path].concat(c.args)));
      saveState();
      c.cdp.onclose.push(() => { if (!exiting && chrome === c) killChrome(c); });
      return c;
    }, e => { failed = true; log('Chrome did not start: ' + e.message); throw e; });
  }
  /** Chrome for the next run: the running one, or a new one (at most 3 restarts per broker). */
  async function getChrome() {
    if (chrome) return chrome;
    if (!starting) {
      if (restarts >= MAX_RESTARTS) {
        const why = 'Chrome stopped ' + (MAX_RESTARTS + 1) + ' times in this broker, so the broker stops; the last stop: ' + lastStop;
        setTimeout(() => { process.stderr.write(why + '\n'); shutdown(2); }, 50);
        throw new Error(why);
      }
      restarts++;
      starting = startChrome().finally(() => { starting = null; });
    }
    return starting;
  }

  /** Close Chrome's pipe, SIGTERM its group, SIGKILL after 2 seconds (D-72). */
  async function stopChrome(c) {
    if (!c) return;
    try { c.child.stdio[3].end(); } catch (e) { /* closed */ }
    try { process.kill(-c.child.pid, 'SIGTERM'); } catch (e) { try { c.child.kill('SIGTERM'); } catch (e2) { /* gone */ } }
    await Promise.race([c.exitedP, new Promise(r => setTimeout(r, 2000))]);
    killChrome(c);
  }

  let shutting = null;
  function shutdown(code) {
    if (shutting) return shutting;
    exiting = true;
    shutting = (async () => {
      log('stopping');
      rmq(f('sock'));
      try { if (server) server.close(); } catch (e) { /* closed */ }
      await stopChrome(chrome);
      rmq(f('profile'));
      for (const n of FILES) rmq(f(n));
      rmq(f('state.json.tmp'));
      if (!failed) rmq(f('broker.log'));
      process.exit(code);
    })();
    return shutting;
  }
  process.on('exit', () => {
    killChrome(chrome);
    rmq(f('sock')); rmq(f('profile'));
    for (const n of FILES) rmq(f(n));
  });
  for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(s, () => { shutdown(0); });
  process.on('uncaughtException', e => { failed = true; log('error: ' + (e && e.stack || e)); shutdown(1); });
  process.on('unhandledRejection', e => { failed = true; log('error: ' + (e && e.stack || e)); });

  try {
    starting = startChrome().finally(() => { starting = null; });
    await starting;
  } catch (e) {
    process.stderr.write('Chrome would not start: ' + e.message + '\n');
    await shutdown(2);
  }
  if (exiting) return;

  let pending = 0, running = 0, idleTimer = null;
  const waiters = [];
  const armIdle = () => {
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => {
      if (!fs.existsSync(D)) { process.exit(0); }
      if (pending === 0) { log('idle for 15 seconds'); shutdown(0); } else armIdle();
    }, IDLE_MS);
  };
  async function acquire() {
    if (running < MAX_RUNS) { running++; return; }
    await new Promise(r => waiters.push(r));
  }
  function release() {
    const w = waiters.shift();
    if (w) w(); else running--;
  }

  async function handle(sock, line) {
    let req;
    try { req = JSON.parse(line); } catch (e) { sock.end(JSON.stringify({ error: 'the request is not one JSON line' }) + '\n'); return; }
    req.metrics = false; // the broker form never reads the page's processor time
    if (exiting) { sock.destroy(); return; }
    pending++;
    clearTimeout(idleTimer);
    sock.write('{"queued":true}\n');
    // the client going away ends its run: runPage removes its context and the slot is freed
    let gone = false, goneRej;
    const aborted = new Promise((_, rej) => { goneRej = rej; });
    aborted.catch(() => {});
    sock.on('close', () => { gone = true; goneRej(new Error('the client went away')); });
    const queuedAt = Date.now();
    let out;
    try {
      await acquire();
      try {
        if (gone) throw new Error('the client went away');
        const c = await getChrome();
        if (exiting) throw new Error('the broker is stopping');
        state.runs++; saveState();
        out = await runPage(c.cdp, browser.kind, req, { queuedMs: Date.now() - queuedAt, aborted });
      } finally { release(); }
    } catch (e) { out = { error: e && e.message || String(e) }; if (!gone) failed = true; }
    pending--;
    if (pending === 0 && !exiting) armIdle();
    if (!gone) { try { sock.end(JSON.stringify(out) + '\n'); } catch (e) { /* client left */ } }
  }

  // half-open: a client may shut down its write side after the request line and still read the answer;
  // only a real disconnect (the socket's close) ends its run
  server = net.createServer({ allowHalfOpen: true }, sock => {
    if (exiting) { sock.destroy(); return; }
    sock.setEncoding('utf8');
    let buf = '', got = false;
    sock.on('error', () => {});
    sock.on('data', d => {
      if (got) return;
      buf += d;
      const i = buf.indexOf('\n');
      if (i >= 0) { got = true; handle(sock, buf.slice(0, i)); }
    });
    sock.on('end', () => {
      if (got) return;
      got = true;
      if (buf.trim()) handle(sock, buf); else sock.end();
    });
  });
  server.on('error', e => { failed = true; process.stderr.write('the broker socket failed: ' + e.message + '\n'); shutdown(2); });
  server.listen(f('sock'), () => {
    try { fs.chmodSync(f('sock'), 0o600); } catch (e) { /* folder is 0700 anyway */ }
    log('serving ' + f('sock'));
    armIdle();
  });
}

// ---- main ----

if (has('which')) {
  try {
    process.stdout.write(JSON.stringify(resolveBrowser(arg('chrome'))) + '\n');
  } catch (e) { process.stderr.write(e.message + '\n'); process.exit(2); }
} else if (has('serve')) {
  const d = arg('serve');
  if (!d) { process.stderr.write('usage: browser.js --serve D\n'); process.exit(2); }
  serve(d).catch(e => { process.stderr.write((e && e.message || String(e)) + '\n'); process.exit(2); });
} else if (has('page')) {
  const scheme = arg('scheme', 'light'), motion = arg('motion', 'no-preference');
  if (scheme !== 'light' && scheme !== 'dark') { process.stderr.write('the colour scheme is light or dark, not ' + scheme + '\n'); process.exit(2); }
  if (motion !== 'reduce' && motion !== 'no-preference') { process.stderr.write('--motion must be reduce or no-preference\n'); process.exit(2); }
  if (!fs.existsSync(arg('page', ''))) { process.stderr.write('the page file does not exist: ' + arg('page') + '\n'); process.exit(2); }
  pagePrivate();
} else {
  process.stderr.write('usage: browser.js --which | --page FILE.html [--chrome PATH ...] [--metrics: also print thread_cpu_ms] | --serve D\n');
  process.exit(2);
}
