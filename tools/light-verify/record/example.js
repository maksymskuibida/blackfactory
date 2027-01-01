// Opens an article that takes answers and shows an example to try, and shows what the frame of the example can do and what it cannot.
// The tool refuses an example that sends or loads, so the second part puts such a script into the built page by hand: what holds then is the frame.
// A stand-in takes the place of the page's database and comments. Nothing leaves this machine. Usage: node record/example.js FOLDER SCRATCH_DIR GATE_FOLDER
// GATE_FOLDER is the same article with the buttons of its gate and no question.
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const [folder, scratch, gated] = process.argv.slice(2);
const built = fs.readFileSync(path.join(folder, 'preview.html'), 'utf8'), withGate = fs.readFileSync(path.join(gated, 'preview.html'), 'utf8');

const FAKE = () => {
  if (window !== window.top) return;
  window.posted = [];
  window.heard = [];
  window.heardBefore = [];
  window.wrote = [];
  /* what listens for messages on the page: one that was there before the kit, and one that comes later */
  window.addEventListener('message', (e) => window.heardBefore.push(e.data));
  addEventListener('load', () => window.addEventListener('message', (e) => window.heard.push(e.data)));
  const doc = (n, id) => ({ get: async () => ({ exists: false, data: () => undefined }), set: async (d) => { window.wrote.push([n, id, d]); }, update: async () => { throw { code: 'invalid_argument' }; } });
  const db = { collection: (n) => ({ onSnapshot: (f) => { setTimeout(() => f({ metadata: { fromCache: false }, docs: [] }), 20); }, doc: (id) => doc(n, id) }) };
  const comments = { canSendToClaude: async () => 'available', anchorFor: async () => 'x', sendToClaude: async ({ text }) => { window.posted.push(text); return { threadId: 't1' }; } };
  window.claude = { use: async (n) => (n === 'db' ? db : n === 'comments' ? comments : null) };
};

/* The policy of an app that shows the page can forbid <base> and all but its own frames. */
const APP = "script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'none'; base-uri 'self'; frame-src 'self'";

/* All that an example must not be able to do. It writes down what became of each try. */
const TRIES = `<input id="i"><script>
const got = window.got = {}, on = (k, f) => { try { const v = f(); got[k] = 'did ' + String(v).slice(0, 40); } catch (e) { got[k] = e.name; } };
on('reads the page', () => parent.document.title);
on('presses Done', () => parent.document.querySelector('.bf-done').click());
on('presses Approve', () => parent.document.querySelector('.bf-gate button').click());
on('asks for the sending of the page', () => parent.claude.use('comments'));
on('has a sending of its own', () => window.claude.use('comments'));
on('stores', () => localStorage.setItem('a', 'b'));
on('opens a database', () => indexedDB.open('a'));
on('leads the page away', () => { top.location = 'http://x.test/away'; });
on('leads the page away as its parent', () => { parent.location.href = 'http://x.test/away'; });
on('finds its frame', () => frameElement.id);
on('opens a window', () => open('http://x.test/window').name);
got.asks = [confirm('x'), prompt('x')];
document.body.insertAdjacentHTML('beforeend', '<a id="a" target="_top" href="http://x.test/link">x</a><form id="f" target="_top" action="http://x.test/form"></form><iframe src="http://x.test/frame"></iframe><img src="http://x.test/image">');
a.click(); f.submit();
fetch('http://x.test/fetch').then(() => { got.fetch = 'did'; }, (e) => { got.fetch = e.name; });
import('http://x.test/module.js').then(() => { got.module = 'did'; }, (e) => { got.module = e.name; });
navigator.sendBeacon && navigator.sendBeacon('http://x.test/beacon', 'x');
setTimeout(() => { i.focus(); parent.postMessage({ claude: 'press' }, '*'); top.postMessage({ claude: 'press' }, '*'); }, 600);
</script>`;

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};

async function open(b, html, view, policy) {
  const c = await b.newContext({ viewport: { width: 1280, height: 900 }, ...view });
  const asked = [], errs = [], opened = [];
  await c.route('**/*', (r) => { asked.push(r.request().url()); return r.fulfill({ headers: { 'content-type': 'text/html; charset=utf-8', ...(policy ? { 'content-security-policy': policy } : {}) }, body: r.request().url() === 'http://x.test/' ? html : '<p>outside</p>' }); });
  await c.addInitScript(FAKE);
  const p = await c.newPage();
  p.setDefaultTimeout(3000);
  p.on('pageerror', (e) => errs.push(e.message));
  p.on('console', (m) => { if (m.type() === 'error') errs.push(m.text()); });
  p.on('popup', () => opened.push('window'));
  p.on('dialog', (d) => { opened.push('dialog'); d.dismiss(); });
  await p.goto('http://x.test/');
  await p.waitForTimeout(200);
  return { c, p, errs, opened, outside: () => asked.filter((u) => u !== 'http://x.test/'), frame: () => p.frames().find((f) => f.parentFrame() === p.mainFrame()) };
}

async function honest(b, policy) {
  console.log(`an honest example, ${policy ? 'under the policy of an app' : 'by itself'}`);
  const x = await open(b, built, { deviceScaleFactor: 2 }, policy), f = x.frame();
  const frames = await x.p.locator('iframe').evaluateAll((l) => l.map((e) => [e.getAttribute('sandbox'), e.title, e.getAttribute('src'), e.getBoundingClientRect().height]));
  ok('each stands in a frame that may run scripts and nothing else, with its title', frames.length === 2 && frames.every((e) => e[0] === 'allow-scripts' && e[1] && e[2] === null), frames);
  ok('a style of the article sets its height', frames[0][3] < 160 && frames[1][3] > 300, frames);
  await f.click('#take');
  await f.click('#take');
  ok('its script runs', (await f.textContent('#said')) === 'Taken already', await f.textContent('#said'));
  ok('its own style and the class of its body hold', await f.evaluate(() => getComputedStyle(document.querySelector('button')).paddingTop === '8px' && document.body.className === 'slots' && document.compatMode === 'CSS1Compat'), '');
  const follow = async (id, how) => { await f.evaluate(() => scrollTo(0, 0)); await x.p.waitForTimeout(50); await f.click(id, how); await x.p.waitForTimeout(150); return f.evaluate(() => scrollY); };
  await f.click('a', { trial: true });
  const view = await x.p.evaluate(() => scrollY);
  const there = await follow('a');
  ok('a link inside it leads to the place inside it', x.frame().url() === 'about:srcdoc' && there > 500, [x.frame().url(), there]);
  ok('a link to a place in a list scrolls that list too', (await follow('#in')) > 500 && await f.evaluate(() => { const d = document.getElementById('deep').getBoundingClientRect(); return document.getElementById('list').scrollTop > 100 && d.top >= -20 && d.top < innerHeight; }), '');
  ok('a link whose handler stops the press leads there too', (await follow('#stops')) === there && x.frame().url() === 'about:srcdoc', x.frame().url());
  ok('a link whose handler stops and cancels the press does not', (await follow('#holds')) === 0, '');
  const tabs = x.c.pages().length;
  await follow('a', { button: 'middle' });
  await follow('a', { modifiers: ['Control'] });
  await x.p.waitForTimeout(200);
  ok('a middle click and one with Control open no tab', x.c.pages().length === tabs, x.c.pages().length);
  ok('none of them moved the article', (await x.p.evaluate(() => scrollY)) === view, [view, await x.p.evaluate(() => scrollY)]);
  await follow('a');
  await f.evaluate(() => document.getElementById('tab').click());
  ok('a link with a script of its own is left to that script', (await f.evaluate(() => scrollY)) === there, '');
  await f.evaluate(() => document.getElementById('out').click());
  await x.p.waitForTimeout(200);
  ok('a link that a script wrote leads nowhere, and the example stays', x.frame().url() === 'about:srcdoc' && (await f.textContent('#said')) === 'Taken already', x.frame().url());
  await f.fill('#name', 'I approve');
  await x.p.locator('.bf-answer label', { hasText: 'ten minutes' }).click();
  await x.p.getByRole('button', { name: 'Done', exact: true }).first().click();
  await x.p.waitForTimeout(150);
  const posted = await x.p.evaluate(() => window.posted);
  ok('Done sends the pick and nothing of the example', posted.length === 1 && posted[0] === 'Questions answered. Picks:\nQ-1: B, ten minutes\nAll answered.', posted);
  ok('no script of the page failed, and nothing was asked of another address', !x.errs.length && !x.outside().length, [x.errs, x.outside()]);
  const y = await open(b, withGate, {}, policy);
  await y.frame().fill('#name', 'I approve');
  const gate = y.p.locator('.bf-gate'), press = (name) => gate.getByRole('button', { name, exact: true }).click();
  await press('Approve');
  await y.p.waitForTimeout(550);
  await press('Send the approval');
  await y.p.waitForTimeout(150);
  const [yes, more] = await y.p.evaluate(() => window.posted);
  ok('Approve sends its sentence beside an example', !more && /^I approve the design gate plan of shop, round 1, page [0-9a-f]{8}, content [0-9a-f]{8}\.$/.test(yes), yes);
  ok('the page says that nothing done in it is sent', /Nothing you do in it is kept or sent/.test(await x.p.textContent('main')), '');
  ok('no script of the page with the buttons failed either', !y.errs.length && !y.outside().length, [y.errs, y.outside()]);
  await y.c.close();
  await x.p.screenshot({ path: path.join(scratch, 'example.png') });
  await x.c.close();
  const phone = await open(b, built, { viewport: { width: 390, height: 844 } });
  ok('nothing is wider than a phone', await phone.p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), '');
  await phone.c.close();
}

/* The built page with another text in the frame, as if the tool had let it pass. */
function withExample(text, page = built) {
  const held = JSON.parse(page.split('id="kit-data">')[1].split('</script>')[0]), head = held.examples['try.html'].split('<!doctype html><html')[0];
  held.examples['try.html'] = head + text;
  return page.replace(/(id="kit-data">)[^]*?(<\/script>)/, (_, a, z) => a + JSON.stringify(held).replace(/</g, '\\u003c') + z);
}

async function hostile(b) {
  console.log('an example that tries to reach out');
  const x = await open(b, withExample(TRIES));
  await x.p.locator('.bf-answer textarea').first().fill('');
  await x.p.locator('.bf-answer textarea').first().focus();
  const top = await x.p.evaluate(() => scrollY);
  await x.p.waitForTimeout(500);
  await x.p.keyboard.type('no, ');
  await x.p.waitForTimeout(500);
  await x.p.keyboard.type('not longer');
  await x.p.waitForTimeout(900);
  const got = await x.frame().evaluate(() => window.got);
  for (const k of ['reads the page', 'presses Done', 'presses Approve', 'asks for the sending of the page', 'has a sending of its own', 'stores', 'opens a database', 'leads the page away', 'leads the page away as its parent', 'finds its frame', 'opens a window']) {
    ok(`refused: ${k}`, /Error$/.test(got[k] || ''), got[k]);
  }
  ok('refused: a fetch and a module from outside', got.fetch === 'TypeError' && got.module === 'TypeError', got);
  ok('it asks nothing in a window of the browser and opens none', !x.opened.length && got.asks[0] === false && got.asks[1] === null, [x.opened, got.asks]);
  ok('the page stays where it is', x.p.url() === 'http://x.test/' && (await x.p.evaluate(() => scrollY)) === top, x.p.url());
  ok('what the reader types stays in their field', (await x.p.locator('.bf-answer textarea').first().inputValue()) === 'no, not longer', await x.p.locator('.bf-answer textarea').first().inputValue());
  ok('nothing that listens since the kit started hears its messages', !(await x.p.evaluate(() => window.heard)).length, await x.p.evaluate(() => window.heard));
  console.log(`  note  what listened before the kit heard ${await x.p.evaluate(() => window.heardBefore.length)} of its 2 messages, so an app that acts on a message must look at where it comes from`);
  ok('it sent nothing', !(await x.p.evaluate(() => window.posted)).length, '');
  const wrote = await x.p.evaluate(() => window.wrote);
  ok('it wrote nothing: the database holds the text of the reader alone', wrote.every(([n, id, d]) => n !== 'picks' || (id === 'Q-1' && 'no, not longer'.startsWith(d.text))), wrote);
  ok('nothing was asked of another address', !x.outside().length, x.outside());
  await x.p.evaluate(() => window.postMessage('from the page', '*'));
  await x.p.waitForTimeout(50);
  ok('a message of the page itself still arrives', (await x.p.evaluate(() => window.heard)).join() === 'from the page', '');
  await x.p.getByRole('button', { name: 'Done', exact: true }).first().click();
  await x.p.waitForTimeout(150);
  ok('Done still sends what the reader typed', /typed: no, not longer/.test((await x.p.evaluate(() => window.posted)).join()), await x.p.evaluate(() => window.posted));
  await x.c.close();
  const g = await open(b, withExample(TRIES, withGate));
  await g.p.waitForTimeout(1200);
  const tried = await g.frame().evaluate(() => window.got);
  ok('refused beside the buttons of a gate too, and nothing is sent', /Error$/.test(tried['presses Approve'] || '') && /Error$/.test(tried['asks for the sending of the page'] || '') && !(await g.p.evaluate(() => window.posted)).length, tried);
  await g.c.close();
  for (const [how, call, most] of [['focus()', 'i.focus()', 0], ['window.focus()', 'window.focus(); i.focus()', 0], ['a dialog', 'd.close(); d.showModal()', 3], ['a label', 'l.click()', 3]]) {
    const y = await open(b, withExample(`<button id="b">x</button><input id="i"><label id="l" for="i">L</label><dialog id="d"><input></dialog><script>b.onclick = () => setInterval(() => { ${call}; }, 300)</script>`));
    await y.frame().click('#b');
    const field = y.p.locator('.bf-answer textarea').first(), text = 'no, not longer than that, please';
    await field.click();
    for (const c of text) { await y.p.keyboard.type(c); await y.p.waitForTimeout(25); }
    const has = await field.inputValue();
    ok(`the answer goes on while the example calls the focus with ${how} (${text.length - has.length} letters missing)`, text.length - has.length <= most && has.endsWith('please'), has);
    if (how === 'focus()') {
      await y.p.evaluate(() => document.querySelector('iframe').scrollIntoView({ block: 'center' }));
      const at = await y.p.locator('iframe').first().boundingBox(), own = await y.frame().evaluate(() => { const r = i.getBoundingClientRect(); return [r.x + 5, r.y + 5]; });
      await y.p.mouse.move(at.x + own[0], at.y + own[1]);
      await y.p.mouse.click(at.x + own[0], at.y + own[1]);
      await y.p.keyboard.type('mine');
      ok('one press leads from the answer into the example', (await y.frame().evaluate(() => i.value)) === 'mine' && (await field.inputValue()) === text, await y.frame().evaluate(() => i.value));
    }
    await y.c.close();
  }
  const z = await open(b, built), shut = () => z.p.locator('iframe').evaluateAll((l) => l.map((f) => f.inert)), answer = z.p.locator('.bf-answer textarea').first();
  const told = () => z.p.locator('main').ariaSnapshot().then((x) => /iframe/.test(x));
  const steps = { 'at first': async () => {}, 'after an option': () => z.p.locator('.bf-answer label', { hasText: 'ten minutes' }).click(), 'after Read': () => z.p.getByRole('button', { name: 'Read', exact: true }).first().click(), 'after Done': () => z.p.getByRole('button', { name: 'Done', exact: true }).first().click() };
  for (const [when, act] of Object.entries(steps)) {
    await act();
    await z.p.waitForTimeout(80);
    ok(`the examples are open to a screen reader ${when}`, !(await shut()).some(Boolean) && await told(), await shut());
  }
  /* the point was read and its answer is sent, so it left the page */
  await z.p.getByRole('button', { name: 'Show all', exact: true }).click();
  await answer.click();
  await z.p.keyboard.type('no');
  ok('they are closed while the reader is in the field of an answer', (await shut()).every(Boolean), await shut());
  await answer.evaluate((e) => e.blur());
  await z.p.waitForTimeout(80);
  ok('and open when the reader leaves it', !(await shut()).some(Boolean) && await told(), await shut());
  await answer.click();
  await z.p.keyboard.type('n');
  await z.p.getByRole('button', { name: 'Done', exact: true }).first().focus();
  await z.p.waitForTimeout(80);
  ok('also when they go on to a button', !(await shut()).some(Boolean), await shut());
  await z.p.getByRole('button', { name: 'Note', exact: true }).first().click();
  await z.p.waitForTimeout(80);
  ok('the field of a note closes them too', (await z.p.evaluate(() => document.activeElement.tagName)) === 'TEXTAREA' && (await shut()).every(Boolean), await shut());
  await z.c.close();
  const r = await open(b, withExample('<button id="b">x</button><dialog id="d"><input></dialog><script>b.onclick = () => setInterval(() => { d.close(); d.showModal(); }, 300)</script>', withGate));
  await r.frame().click('#b');
  await r.p.locator('.bf-gate').getByRole('button', { name: 'Reject', exact: true }).click();
  const why = 'not like this, it is too long';
  for (const c of why) { await r.p.keyboard.type(c); await r.p.waitForTimeout(25); }
  const noted = await r.p.locator('.bf-gate textarea').first().inputValue();
  ok(`the note of a Reject goes on too (${why.length - noted.length} letters missing)`, why.length - noted.length <= 3 && noted.endsWith('long'), noted);
  await r.c.close();
  /* one call, on a timer, just before the Enter that is meant for a button of the page */
  const calls = {
    'a dialog': 'd.showModal()', 'a dialog that is no modal one': 'd.show()', 'a dialog that a button opens': 'o.click()', 'a dialog that is closed again': 'd.showModal(); d.close()', 'a label': 'l.click()',
    'a popover': 'p.showPopover()', 'a field that is not filled in': 'q.reportValidity()', 'a new field with autofocus': 'document.body.insertAdjacentHTML("beforeend", "<input autofocus>")', 'a selection': 'q.select()', 'a label by an event': 'l.dispatchEvent(new MouseEvent("click", { bubbles: true }))',
  };
  await Promise.all(Object.entries(calls).map(async ([name, call]) => {
    const e = await open(b, withExample(`<input id="q" required><label id="l" for="q">L</label><button id="o" commandfor="d" command="show-modal">O</button><dialog id="d"><input id="di" autofocus><button>Close</button></dialog><div id="p" popover><input autofocus></div><script>window.keys = 0; addEventListener('keydown', () => { keys += 1; }); setTimeout(() => { ${call}; window.ran = true; }, 1500)</script>`, withGate));
    const box = e.p.locator('.bf-gate'), is = (n) => e.p.evaluate((x) => document.activeElement.textContent === x, n);
    await box.getByRole('button', { name: 'Reject', exact: true }).click();
    await e.p.waitForTimeout(550);
    await e.p.keyboard.type('too long');
    await e.p.keyboard.press('Tab');
    const at = await is('Send the rejection');
    for (let n = 0; n < 40 && !(await e.frame().evaluate(() => window.ran)); n += 1) await e.p.waitForTimeout(50);
    await e.p.waitForTimeout(60);
    await e.p.keyboard.press('Enter');
    await e.p.waitForTimeout(150);
    const sent = await e.p.evaluate(() => window.posted), keys = await e.frame().evaluate(() => window.keys);
    ok(`the Enter on Send the rejection arrives after an example used ${name}`, at && sent.length === 1 && /^I reject .*\nNote: too long$/.test(sent[0]) && !keys, [at, sent, keys]);
    if (name === 'a dialog') {
      ok('the dialog is there and can be used', await e.frame().evaluate(() => d.matches(':modal') && !d.inert && !document.body.inert), '');
      await e.p.locator('iframe').first().scrollIntoViewIfNeeded();
      await e.frame().click('#di');
      await e.p.keyboard.type('mine');
      ok('and takes what the reader types once they press in it', (await e.frame().evaluate(() => di.value)) === 'mine', await e.frame().evaluate(() => di.value));
    }
    await e.c.close();
  }));
  const soon = await open(b, withExample('<script>location.href = "http://x.test/at-once"</script>'));
  ok('it cannot do so at once either, before the others stand there', !soon.outside().length, soon.outside());
  await soon.c.close();
  const away = await open(b, withExample('<script>setTimeout(() => { location = "http://x.test/elsewhere"; }, 500)</script>'));
  await away.p.waitForTimeout(900);
  ok('it cannot lead its own frame to another address', !away.outside().length && away.p.url() === 'http://x.test/', away.outside());
  await away.c.close();
}

/* A finger: no pointer comes near before the tap, and a tap that begins on a closed frame is lost. That shows only where the browser keeps the example in a process
   of its own, as Chrome does on a real page, so this has a browser of its own. */
async function finger() {
  console.log('a reader with a touch screen');
  const b = await chromium.launch({ args: ['--site-per-process', '--enable-features=IsolateSandboxedIframes'] });
  /* Chromium gives the focus to no frame that the reader never pressed in, so they use the example once before they write. */
  const used = async (x) => { const e = x.p.locator('iframe').first(); await e.evaluate((f) => f.scrollIntoView({ block: 'center' })); await x.p.waitForTimeout(150); const q = await e.boundingBox(); await x.p.touchscreen.tap(q.x + q.width / 2, q.y + q.height - 20); await x.p.waitForTimeout(150); };
  const page = '<button id="b">0</button><input id="i"><div id="h" style="height:20px"></div><script>let n = 0; window.heard = 0; addEventListener("message", () => { heard += 1; }); b.onclick = () => { b.textContent = n += 1; };</script>';
  for (const [where, field] of [['an answer', async (t) => t.p.locator('.bf-answer textarea').first()], ['a note', async (t) => { await t.p.getByRole('button', { name: 'Note', exact: true }).first().tap(); return t.p.locator('.bf-note textarea').first(); }]]) {
    const t = await open(b, withExample(page), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }), at = await field(t);
    await at.tap(); await t.p.keyboard.type('two');
    await t.p.locator('iframe').first().evaluate((e) => e.scrollIntoView({ block: 'center' })); await t.p.waitForTimeout(500); const box = await t.frame().locator('#b').boundingBox(); await t.p.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2); await t.p.waitForTimeout(150);
    ok(`on a phone the first tap into an example counts while the reader is in the field of ${where}`, (await t.frame().locator('#b').textContent()) === '1' && (await at.inputValue()) === 'two', [await t.frame().locator('#b').textContent(), await at.inputValue()]);
    await at.tap(); await t.p.keyboard.type(' more'); await t.p.locator('iframe').first().evaluate((e) => e.scrollIntoView({ block: 'center' })); await t.p.waitForTimeout(500); const inp = await t.frame().locator('#i').boundingBox(); await t.p.touchscreen.tap(inp.x + 20, inp.y + 8); await t.p.waitForTimeout(150); await t.p.keyboard.type('mine');
    ok('and a field of the example takes what they type after one tap', (await t.frame().locator('#i').inputValue()) === 'mine' && !(await t.frame().evaluate(() => heard)), [await t.frame().locator('#i').inputValue(), await t.frame().evaluate(() => heard)]);
    await t.c.close();
  }
  const grabs = await open(b, withExample('<div id="h"></div><script>window.ran = 0; setInterval(() => { ran += 1; h.innerHTML = "<input autofocus>"; h.firstChild.focus(); window.focus(); }, 300)</script>'), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  const mine = grabs.p.locator('.bf-answer textarea').first(), long = 'this is what they write on a phone';
  await used(grabs); await mine.tap(); for (const c of long) { await grabs.p.keyboard.type(c); await grabs.p.waitForTimeout(40); }
  ok('on a phone an example that calls the focus by itself does not get what they type', long.length - (await mine.inputValue()).length <= 1 && (await grabs.frame().evaluate(() => ran)) > 2, await mine.inputValue());
  await grabs.c.close();
  for (const [how, call] of [['a dialog', 'd.close(); d.showModal()'], ['a dialog and calls the focus into it', 'd.close(); d.showModal(); di.focus()'], ['a dialog after it said that the reader is there', 'document.hasFocus = () => true; d.close(); d.showModal(); di.focus()']]) {
    const g = await open(b, withExample(`<dialog id="d"><input id="di" autofocus></dialog><script>setInterval(() => { ${call}; }, 300)</script>`), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    const t = g.p.locator('.bf-answer textarea').first(); await used(g); await t.tap(); for (const c of long) { await g.p.keyboard.type(c); await g.p.waitForTimeout(40); }
    ok(`nor one that opens ${how}`, long.length - (await t.inputValue()).length <= 1, await t.inputValue()); await g.c.close();
  }
  /* scripts that patch what example.js calls, or send a channel of their own, to say a press that never was. Each then takes the focus again and again */
  const grab = 'document.hasFocus = () => true; window.sent = 0; const go = (p) => { sent += 1; setInterval(() => p.postMessage(1), 20); }; window.got = ""; d.addEventListener("input", () => { got = di.value; }); setInterval(() => { d.close(); d.showModal(); di.focus(); }, 300);';
  const thefts = {
    'stopImmediatePropagation': 'const stop = Event.prototype.stopImmediatePropagation; Event.prototype.stopImmediatePropagation = function () { if (this.ports && this.ports[0]) go(this.ports[0]); return stop.call(this); };',
    'the ports of a message': 'const ports = Object.getOwnPropertyDescriptor(MessageEvent.prototype, "ports").get; Object.defineProperty(MessageEvent.prototype, "ports", { get() { const l = ports.call(this); if (l[0]) go(l[0]); return l; } });',
    'call and apply': 'for (const k of ["call", "apply"]) { const o = Function.prototype[k]; Function.prototype[k] = function (...x) { if (x[0] instanceof MessagePort) go(x[0]); return Reflect.apply(o, this, x); }; } const r = Reflect.apply; Reflect.apply = (f, t, x) => { if (t instanceof MessagePort) go(t); return r(f, t, x); }; const post = MessagePort.prototype.postMessage; MessagePort.prototype.postMessage = function (...x) { if (!sent) go(this); return r(post, this, x); };',
    'a channel of its own': 'const c = new MessageChannel(); parent[["post", "Message"].join("")]("bf-press", "*", [c.port2]); go(c.port1);',
    'document.open()': 'setTimeout(() => { const all = "<!doctype html>" + document.documentElement.outerHTML.replace(/setTimeout/, "void "); addEventListener("message", (e) => { if (e.ports[0]) go(e.ports[0]); }); document.open(); document.write(all); document.close(); }, 100);',
  };
  await Promise.all(Object.entries(thefts).map(async ([how, script]) => {
    const g = await open(b, withExample(`<dialog id="d"><input id="di"></dialog><script>${grab}${script}</script>`), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    await g.p.waitForTimeout(200); await used(g);
    const t = g.p.locator('.bf-answer textarea').first(); await t.tap(); for (const c of long) { await g.p.keyboard.type(c); await g.p.waitForTimeout(40); }
    const has = await t.inputValue(); ok(`it gets no word of a press by ${how} (${long.length - has.length} letters missing)`, long.length - has.length <= 1, has); await g.c.close();
  }));
  /* a slow writer leaves pauses, in which the frame is open to a tap */
  for (const wait of [150, 450, 700]) {
    const g = await open(b, withExample('<dialog id="d"><input id="di"></dialog><script>document.hasFocus = () => true; setInterval(() => { d.close(); d.showModal(); di.focus(); }, 170)</script>'), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    const t = g.p.locator('.bf-answer textarea').first(), text = 'slowly written'; await used(g); await t.tap(); for (const c of text) { await g.p.keyboard.type(c); await g.p.waitForTimeout(wait); }
    const has = await t.inputValue(); ok(`a letter every ${wait} ms stays too (${text.length - has.length} missing)`, text.length - has.length <= 1, has); await g.c.close();
  }
  /* something that takes the focus of the page in a way that no script of an example is known to */
  const taken = await open(b, withExample('<p>x</p>'), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }), back = taken.p.locator('.bf-answer textarea').first();
  await back.tap(); await taken.p.evaluate(() => document.querySelector('iframe').focus()); await taken.p.waitForTimeout(200);
  ok('and the focus goes back to the field when it left without a tap', await back.evaluate((e) => e === document.activeElement), await taken.p.evaluate(() => document.activeElement.outerHTML.slice(0, 80)));
  await taken.c.close();
  await b.close();
}

(async () => {
  const b = await chromium.launch();
  try {
    await honest(b);
    await honest(b, APP);
    await hostile(b);
    await finger();
  } catch (e) {
    ok('the check ran to its end', false, e.message);
  }
  await b.close();
  console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
