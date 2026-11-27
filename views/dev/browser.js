#!/usr/bin/env node
/* Draw one page in a local headless Chrome and print what happened, as JSON. Test tool only (C-32, D-67, TH-9).
 *
 *   node views/dev/browser.js --chrome PATH --page FILE.html --width 1280 --height 800 --scheme light|dark
 *                             [--script FILE.js] [--init FILE.js] [--timeout MS] [--hash #FRAGMENT] [--motion reduce|no-preference]
 *
 * The test script may call `await window.bfKey('Enter')` (or ' ', 'Tab', an arrow key, 'Escape'): the key goes in as real browser key input
 * on the focused element, not as a script click.
 *
 * Chrome is started by its path with an argument list and no shell, with a fresh temporary profile and its
 * DevTools port bound to 127.0.0.1 on a port Chrome picks itself. Every request that leaves the page is blocked and
 * its address reported; only the page file itself (file:) and data: and blob: addresses are let through. Chrome is
 * stopped and its profile removed when the run ends, however it ends.
 *
 * The optional --init file runs in the page before any of its own script (a stand-in for services the page expects).
 * The optional script is the body of an async function run in the page after load; its return value comes back as
 * `result`. The output is one JSON object: errors (script errors and error messages of the page), blocked (each outside
 * address asked for), scroll (page and viewport sizes and positions), focused (the focused element), result.
 * Exit 0 with the JSON; exit 2 with a reason on stderr when no run could be made. Standard library only. */
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const { spawn } = require('child_process');

function arg(name, dflt) {
  const i = process.argv.indexOf('--' + name);
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : dflt;
}
function die(msg) { process.stderr.write(String(msg) + '\n'); cleanup(); process.exit(2); }

const chromePath = arg('chrome');
const pageFile = arg('page');
const width = parseInt(arg('width', '1280'), 10);
const height = parseInt(arg('height', '800'), 10);
const scheme = arg('scheme', 'light');
const scriptFile = arg('script');
const motion = arg('motion', 'no-preference');
if (motion !== 'reduce' && motion !== 'no-preference') { process.stderr.write('--motion must be reduce or no-preference\n'); process.exit(2); }
const timeoutMs = parseInt(arg('timeout', '180000'), 10);

let child = null;
let profile = null;
function cleanup() {
  if (child && child.exitCode === null) { try { child.kill('SIGKILL'); } catch (e) { /* gone */ } }
  child = null;
  if (profile) { try { fs.rmSync(profile, { recursive: true, force: true }); } catch (e) { /* best effort */ } profile = null; }
}
process.on('exit', cleanup);
for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(s, () => { cleanup(); process.exit(2); });
const watchdog = setTimeout(() => die('the page run took longer than ' + timeoutMs + ' ms'), timeoutMs);

if (!chromePath || !pageFile) die('usage: browser.js --chrome PATH --page FILE.html [--width W --height H --scheme light|dark --script FILE --hash #FRAGMENT --motion reduce|no-preference]');
if (scheme !== 'light' && scheme !== 'dark') die('the colour scheme is light or dark, not ' + scheme);
if (typeof WebSocket === 'undefined') die('this node has no built-in WebSocket (node 22 or newer is needed)');
if (!fs.existsSync(pageFile)) die('the page file does not exist: ' + pageFile);
const script = scriptFile ? fs.readFileSync(scriptFile, 'utf8') : '';
const initFile = arg('init');
const initScript = initFile ? fs.readFileSync(initFile, 'utf8') : '';

const sleep = ms => new Promise(r => setTimeout(r, ms));

function getJson(port, p) {
  return new Promise((resolve, reject) => {
    const req = http.get({ host: '127.0.0.1', port, path: p }, res => {
      let b = '';
      res.on('data', d => { b += d; });
      res.on('end', () => { try { resolve(JSON.parse(b)); } catch (e) { reject(e); } });
    });
    req.on('error', reject);
  });
}

async function startChrome() {
  profile = fs.mkdtempSync(path.join(os.tmpdir(), 'bf-chrome-'));
  const args = [
    '--headless=new', '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1',
    '--user-data-dir=' + profile, '--no-first-run', '--no-default-browser-check', '--disable-extensions',
    '--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-default-apps',
    '--disable-breakpad', '--metrics-recording-only', '--mute-audio', '--hide-scrollbars=false',
    // Chrome's own sandbox cannot start inside the check sandbox; the page is a local file with every outside request blocked.
    '--no-sandbox', 'about:blank',
  ];
  let exited = null;
  try {
    child = spawn(chromePath, args, { shell: false, stdio: ['ignore', 'ignore', 'pipe'] });
  } catch (e) { die('Chrome did not start: ' + e.message); }
  let errText = '';
  child.stderr.on('data', d => { if (errText.length < 4000) errText += d; });
  child.on('error', e => { exited = 'Chrome did not start: ' + e.message; });
  child.on('exit', (c, s) => { exited = 'Chrome stopped early (' + (c !== null ? 'code ' + c : 'signal ' + s) + '): ' + errText.trim().slice(-500); });
  const portFile = path.join(profile, 'DevToolsActivePort');
  for (let i = 0; i < 300; i++) {
    if (exited) die(exited);
    if (fs.existsSync(portFile)) {
      const lines = fs.readFileSync(portFile, 'utf8').split('\n');
      const port = parseInt(lines[0], 10);
      if (port > 0) return port;
    }
    await sleep(100);
  }
  die('Chrome opened no DevTools port in 30 seconds');
}

class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.next = 1; this.waiting = new Map(); this.handlers = [];
    this.opened = new Promise((res, rej) => { this.ws.onopen = res; this.ws.onerror = () => rej(new Error('the DevTools socket failed')); });
    this.ws.onmessage = ev => {
      const m = JSON.parse(ev.data);
      if (m.id && this.waiting.has(m.id)) {
        const { res, rej } = this.waiting.get(m.id); this.waiting.delete(m.id);
        if (m.error) rej(new Error(m.error.message)); else res(m.result);
      } else if (m.method) this.handlers.forEach(h => h(m.method, m.params));
    };
  }
  send(method, params) {
    const id = this.next++;
    return new Promise((res, rej) => { this.waiting.set(id, { res, rej }); this.ws.send(JSON.stringify({ id, method, params: params || {} })); });
  }
  on(h) { this.handlers.push(h); }
}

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

async function main() {
  const port = await startChrome();
  const targets = await getJson(port, '/json/list');
  const tgt = targets.find(t => t.type === 'page');
  if (!tgt) die('Chrome offered no page to draw in');
  const cdp = new Cdp(tgt.webSocketDebuggerUrl);
  await cdp.opened;

  const errors = [], blocked = [];
  let loaded = false;
  const pageUrl = 'file://' + path.resolve(pageFile).split(path.sep).map(encodeURIComponent).join('/') + arg('hash', '');
  cdp.on((method, p) => {
    if (method === 'Runtime.exceptionThrown') {
      const d = p.exceptionDetails || {};
      errors.push(((d.exception && (d.exception.description || d.exception.value)) || d.text || 'script error') + (d.lineNumber !== undefined ? ' (line ' + (d.lineNumber + 1) + ')' : ''));
    } else if (method === 'Runtime.consoleAPICalled' && p.type === 'error') {
      errors.push('console.error: ' + (p.args || []).map(a => a.value !== undefined ? a.value : a.description || a.type).join(' '));
    } else if (method === 'Log.entryAdded' && p.entry.level === 'error' && p.entry.source !== 'network') {
      errors.push('log: ' + p.entry.text);
    } else if (method === 'Runtime.bindingCalled' && p.name === 'bfKey') {
      const k = p.payload, code = k === ' ' ? 'Space' : k;
      const base = { key: k, code, windowsVirtualKeyCode: { Enter: 13, ' ': 32, Tab: 9, ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Escape: 27 }[k] || 0 };
      const text = k === 'Enter' ? '\r' : k === ' ' ? ' ' : '';
      (async () => {
        await cdp.send('Input.dispatchKeyEvent', Object.assign({ type: text ? 'keyDown' : 'rawKeyDown', text }, base));
        await cdp.send('Input.dispatchKeyEvent', Object.assign({ type: 'keyUp' }, base));
        await cdp.send('Runtime.evaluate', { expression: 'window.__bfKeyDone && window.__bfKeyDone()' });
      })().catch(e => {
        errors.push('bfKey ' + k + ': ' + (e && e.message ? e.message : String(e)));
        cdp.send('Runtime.evaluate', { expression: 'window.__bfKeyDone && window.__bfKeyDone()' }).catch(() => {});
      });
    } else if (method === 'Page.loadEventFired') {
      loaded = true;
    } else if (method === 'Fetch.requestPaused') {
      const url = p.request.url;
      const inside = /^(file:|data:|blob:|about:)/i.test(url);
      if (inside) cdp.send('Fetch.continueRequest', { requestId: p.requestId }).catch(() => {});
      else {
        blocked.push(url);
        cdp.send('Fetch.failRequest', { requestId: p.requestId, errorReason: 'BlockedByClient' }).catch(() => {});
      }
    }
  });

  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');
  await cdp.send('Log.enable');
  await cdp.send('Network.enable');
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: true });
  await cdp.send('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
  // a page in a headless Chrome is not the focused one: without this its focus and blur events never fire
  await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }, { name: 'prefers-reduced-motion', value: motion }] });
  await cdp.send('Runtime.addBinding', { name: 'bfKey' });
  await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: "window.bfKey = (function (raw) { return function (k) { return new Promise(function (r) { window.__bfKeyDone = r; raw(k); }); }; })(window.bfKey);" });
  if (initScript) await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: initScript });
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  await cdp.send('Page.navigate', { url: pageUrl });
  for (let i = 0; i < 300 && !loaded; i++) await sleep(100);
  if (!loaded) die('the page did not finish loading in 30 seconds');
  // let the page's own start-up and any blocked request settle
  await cdp.send('Runtime.evaluate', {
    expression: 'new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 150))))',
    awaitPromise: true,
  });

  let result = null;
  if (script) {
    const r = await cdp.send('Runtime.evaluate', {
      expression: '(async () => {\n' + script + '\n})()', awaitPromise: true, returnByValue: true, userGesture: true,
    });
    if (r.exceptionDetails) {
      const d = r.exceptionDetails;
      errors.push('test script: ' + ((d.exception && (d.exception.description || d.exception.value)) || d.text));
    } else result = r.result.value === undefined ? null : r.result.value;
    await cdp.send('Runtime.evaluate', { expression: 'new Promise(r => requestAnimationFrame(() => setTimeout(r, 50)))', awaitPromise: true });
  }
  const m = await cdp.send('Runtime.evaluate', { expression: MEASURE, returnByValue: true });
  const out = Object.assign({ errors, blocked, width, height, scheme, result }, m.result.value);
  process.stdout.write(JSON.stringify(out) + '\n');
  clearTimeout(watchdog);
  cleanup();
  process.exit(0);
}

main().catch(e => die(e && e.message || e));
