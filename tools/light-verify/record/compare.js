// Reads an article after a yes, as a reader would who gave it: the marks since the yes, those since the last look, and both.
// Usage: node record/compare.js SCRATCH_DIR     (the folder that compare.sh fills; needs Playwright)
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const work = process.argv[2];

/* The page's database as the page meets it, kept in the browser. */
const FAKE = () => {
  const all = () => JSON.parse(localStorage.getItem('fakedb') || '{}'), put = (v) => localStorage.setItem('fakedb', JSON.stringify(v));
  const subs = []; const snap = (n) => ({ metadata: { fromCache: false }, docs: Object.entries(all()[n] || {}).map(([id, d]) => ({ id, exists: true, data: () => d })) });
  const tell = (n) => subs.filter((s) => s.n === n).forEach((s) => s.f(snap(n)));
  const db = { collection: (n) => ({ onSnapshot: (f) => { subs.push({ n, f }); setTimeout(() => f(snap(n)), 30); }, doc: (id) => ({
    get: async () => ({ exists: !!(all()[n] || {})[id], data: () => (all()[n] || {})[id] }),
    set: async (d) => { const v = all(); (v[n] = v[n] || {})[id] = d; put(v); setTimeout(() => tell(n), 5); },
    update: async (d) => { const v = all(); if (!(v[n] || {})[id]) throw { code: 'invalid_argument' }; Object.assign(v[n][id], d); put(v); setTimeout(() => tell(n), 5); } }) }) };
  window.claude = { use: async (n) => (n === 'db' ? db : null) };
};

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};
const same = (what, seen, wanted) => ok(what, JSON.stringify(seen) === JSON.stringify(wanted), seen);

(async () => {
  const b = await chromium.launch();
  const reader = async () => {
    const c = await b.newContext({ viewport: { width: 1000, height: 900 } }); const errs = []; let v = 1;
    await c.route('**/*', (r) => (r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `v${v}/visits/preview.html`), 'utf8') }) : r.abort()));
    await c.addInitScript(FAKE);
    const p = await c.newPage(); p.setDefaultTimeout(3000); p.on('pageerror', (e) => errs.push(e.message));
    const at = (id) => p.locator(`[data-point="${id}"]`);
    return {
      p, c, errs, at,
      open: async (n) => { v = n; await p.goto('http://x.test/'); await p.waitForTimeout(250); },
      state: (id) => p.evaluate((i) => bfKit.state(i), id),
      read: (id) => p.evaluate((i) => { const e = document.querySelector(`[data-point="${i}"]`); const box = e.querySelector('.bf-acts') || [...e.parentElement.querySelectorAll('.bf-acts')].find((x) => e.compareDocumentPosition(x) & 4); [...box.querySelectorAll('button')].find((x) => x.textContent === 'Read').click(); }, id),
      /* the words of each mark of a point, in the order of the page: + new and - gone since the yes, and the same doubled since the last look */
      marks: (id) => p.evaluate((i) => [...document.querySelectorAll(`[data-point="${i}"] :is(ins, del, .bf-new, .bf-gone)`)].map((e) => ({ INS: '+', DEL: '-' }[e.tagName] || (e.matches('.bf-new') ? '++' : '--')) + e.textContent), id),
      after: (id) => p.evaluate((i) => { const e = document.querySelector(`[data-point="${i}"]`); const l = [...e.querySelectorAll('.bf-yes')]; for (let n = e.nextElementSibling; n && n.hasAttribute('data-bf'); n = n.nextElementSibling) if (n.matches('.bf-yes')) l.push(n); return l.map((x) => (x.querySelector('summary') || x).textContent); }, id),
      news: () => p.locator('[data-kit="news"] > p').allInnerTexts(),
    };
  };

  console.log('a reader who never opened the earlier article');
  let r = await reader(); await r.open(2);
  same('changed words are marked where they stand', await r.marks('reminder'), ['+short', '-one day', '+two days']);
  same('what the writer marked stays, and only the rest is added', await r.marks('keep'), ['-an hour', '+ten minutes', '-Nothing', '+A clock']);
  same('nothing on a point that did not change', [await r.marks('same'), await r.after('same')], [[], []]);
  same('a promise shown in a point is marked in its own words', await r.marks('rests'), ['-one day', '+two', '+ days']);
  same('a promise behind a button is named', await r.after('rests'), ['Changed since your last yes: P-3']);
  await r.at('rests').locator('.bf-open').click();
  same('and marked once it is opened', (await r.marks('rests')).slice(3), ['-stays', '+runs down']);
  same('more than half is new: the earlier words in a fold', [await r.marks('rewritten'), await r.after('rewritten')], [[], ['How it read at your last yes']]);
  same('a drawing that changed is told', (await r.after('drawing')).map((x) => x.slice(0, 38)), ['changed since your last yes in a picture'].map((x) => x.slice(0, 38)));
  same('a new point says so', await r.after('phone'), ['new since your last yes']);
  same('and not twice where the writer marked all of it', [await r.marks('whole'), await r.after('whole')], [['+Text for the blind is there.'], []]);
  ok('a closed fold names the change in it', await r.p.locator('summary', { hasText: 'Deeper' }).locator('.change').isVisible(), 0);
  const news = await r.news();
  ok('the news name what is changed, new and gone since the yes', news.length === 3 && news[0].startsWith('Changed since your last yes: A visit') && news[1] === 'New since your last yes: The desk calls who has no phone., Text for the blind is there.' && news[2] === 'No longer on the page since your last yes: The list can be saved as a file., Colours of the desk', news);
  ok('and nothing of a last look', !news.join().includes('last looked'), news);
  await r.p.getByRole('button', { name: 'Show what changed' }).click();
  ok('one switch hides them all', await r.p.evaluate(() => [...document.querySelectorAll('del, .bf-yes')].every((e) => !e.getClientRects().length) && getComputedStyle(document.querySelector('ins')).textDecorationLine === 'none'), 0);
  same('no errors', r.errs, []); await r.c.close();

  console.log('a reader who marked the approved article as read');
  r = await reader(); await r.open(1);
  same('no marks on the first article', [await r.p.locator('ins, del, .bf-yes').count(), await r.news()], [0, []]);
  const points = ['reminder', 'keep', 'both', 'same', 'rests', 'rewritten', 'drawing', 'export', 'colours'];
  for (const id of points) await r.read(id);
  await r.p.waitForTimeout(200); await r.open(2);
  same('only what changed comes back', await Promise.all(['reminder', 'keep', 'both', 'same', 'rests', 'rewritten', 'drawing'].map(r.state)), ['changed', 'changed', 'changed', 'read', 'changed', 'changed', 'changed']);
  same('words changed in both ways stand there once and say both', await r.marks('both'), ['-eight', '--eight', '+nine', '++nine']);
  ok('the two kinds have names of their own', await r.p.evaluate(() => { const e = document.querySelector('[data-point="both"]'); return e.querySelector('del').title === 'gone since your last yes' && e.querySelector('del > .bf-gone').title === 'gone since you last looked'; }), 0);
  const two = await r.news();
  ok('and lines of their own', two.some((x) => x.startsWith('Changed since you last looked')) && two.some((x) => x.startsWith('Changed since your last yes')) && two.some((x) => x.startsWith('No longer on the page since you last looked')) && two.some((x) => x.startsWith('No longer on the page since your last yes')), two);
  await r.p.screenshot({ path: path.join(work, 'both.png'), fullPage: true });
  await r.read('both'); await r.p.waitForTimeout(100);
  same('once it is read again only the mark of the yes is left', [await r.state('both'), await r.marks('both')], ['read', ['-eight', '+nine']]);
  await r.p.waitForTimeout(200); await r.open(3);
  same('a later change is new since the look, and the older one is not', [await r.state('both'), await r.marks('both')], ['changed', ['-eight', '+nine', '-noon', '--noon', '+one', '++one']]);
  await r.p.waitForTimeout(100);
  const x = await r.p.evaluate(() => { const e = document.querySelector('[data-point="both"] p'); return e.textContent; });
  same('no word stands there twice', x, 'The desk opens at eightnine and closes at noonone on every working day of the week.');
  for (const [w, s] of [[1000, 'light'], [1000, 'dark'], [390, 'light'], [390, 'dark']]) {
    await r.p.emulateMedia({ colorScheme: s }); await r.p.setViewportSize({ width: w, height: 844 }); await r.p.waitForTimeout(100);
    const over = await r.p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    ok(`no sideways scroll ${w} ${s}`, over <= 0, over);
    await r.p.screenshot({ path: path.join(work, `three-${w}-${s}.png`), fullPage: true });
  }
  same('no errors', r.errs, []); await r.c.close();

  console.log('an article with no place for the news');
  r = await reader(); await r.open(4);
  same('what is gone stands below the first heading', await r.p.locator('h1 + p.bf-news').innerText(), 'No longer on the page since your last yes: The list can be saved as a file., Colours of the desk');
  same('no errors', r.errs, []); await r.c.close();

  console.log('an article after a yes that it cannot be compared with');
  for (const [n, where, why] of [[5, '[data-kit="news"] > p', 'no article of this design was recorded when you gave it.'], [6, 'h1 + p.bf-news', 'what stood on the article then was not kept.']]) {
    r = await reader(); await r.open(n);
    same('it says so in one line, and why', await r.p.locator(where).allInnerTexts(), [`This page cannot be compared with your last yes: ${why}`]);
    same('and marks nothing', [await r.p.locator('ins, del, .bf-yes').count(), r.errs], [0, []]); await r.c.close();
  }

  console.log('what the writer marked, and what the tool adds to it');
  const broken = [];
  /* the marks since the yes at the point "x", then its tags and folds, then the lines of the news. A reader who read the earlier article comes with `seen` */
  const pair = async (name, seen) => {
    const c = await b.newContext(); await c.addInitScript(FAKE); const p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message)); let v = 'a';
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `pairs/${name}-b/preview.html`), 'utf8') }) : z.abort()));
    if (seen) {
      await c.unroute('**/*');
      await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `pairs/${name}-${v}/preview.html`), 'utf8').split(`"key":"${name}-${v}"`).join('"key":"same"') }) : z.abort()));
      await p.goto('http://x.test/'); await p.waitForTimeout(150);
      await p.evaluate(() => [...document.querySelectorAll('button')].filter((x) => x.textContent === 'Read').forEach((x) => x.click())); await p.waitForTimeout(150); v = 'b';
    }
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const got = await p.evaluate(() => {
      const e = document.querySelector('[data-point="x"]'), near = [...e.querySelectorAll('.bf-tag, details')]; for (let n = e.nextElementSibling; n && n.hasAttribute('data-bf'); n = n.nextElementSibling) near.push(...[n, ...n.querySelectorAll('.bf-tag, details')].filter((x) => x.matches('.bf-tag, details')));
      return { marks: [...e.querySelectorAll('ins, del')].map((x) => (x.localName === 'ins' ? '+' : '-') + x.textContent), told: near.filter((x) => !x.hidden).map((x) => (x.querySelector('summary') || x).textContent.slice(0, 34)), state: bfKit.state('x'),
        news: [...document.querySelectorAll('[data-kit="news"] > p')].map((x) => x.textContent), dead: [...document.querySelectorAll('[data-kit="news"] a')].filter((x) => !x.textContent.trim()).length };
    });
    await c.close(); return got;
  };
  const told = async (what, name, marks, by = []) => { const g = await pair(name); same(what, [g.marks, g.told], [marks, by]); return g; };
  await told('a word that both texts share is not struck again', 'hour', ['-an hour', '+an evening']);
  await told('nor "at"', 'eight', ['-at eight', '+at nine']);
  await told('nor with data-was', 'was', ['-an hour', '+an evening']);
  await told('nor in a longer run', 'euros', ['-5 euros a month and 9 euros a year', '+6 euros a month and 10 euros a year']);
  await told('nor with marks inside a word and without a blank', 'joined', ['-one', '+two', '+s']);
  await told('a word that stands in the new text still is not gone', 'still', ['-eight', '+at nine']);
  await told('a point that the writer rewrote has no fold beside the marks', 'rewritten2', ['-Old bookings move to a list.', '+The search finds each visit by its name.']);
  await told('nor one that is struck out', 'struck', ['-Old bookings move to a list.']);
  await told('a sign that the writer left out is marked', 'minus', ['+about', '+-']);
  await told('a second loss of the same words is marked', 'desk', ['-the old desk', '+a new room', '-the old desk']);
  const old = await told('marks of the approved article are none any more', 'leftover', []);
  same('and its point is not in the news', old.news, []);
  same('a reader who read it finds it read and with no mark', await (async () => { const g = await pair('leftover', true); return [g.state, g.marks, g.news]; })(), ['read', [], []]);
  await told('beside them a real change is marked', 'leftover2', ['+at most']);
  await told('a mark around a whole point gives way to what changed in it', 'around', ['-ten', '+two']);
  await told('words in a drawing are told at the point', 'svg', [], ['changed since your last yes in a p']);
  await told('also when they are only gone', 'svgmid', [], ['changed since your last yes in a p']);
  await told('words gone from the end of a drawing are marked beside it', 'svggone', ['-one']);
  for (const name of ['svg', 'svgmid']) { const g = await pair(name, true); ok(`and since the last look (${name})`, g.told.some((x) => x.startsWith('changed in a picture, a drawing')) && g.told.length === 2, g.told); }
  await told('an example that changed is told at the point', 'example', [], ['changed since your last yes in a p']);
  await told('one that did not is not, beside words that changed', 'besideexample', ['-eight', '+nine']);
  const seen = await pair('example', true);
  ok('and since the last look', seen.state === 'changed' && seen.told.some((x) => x.startsWith('changed in a picture, a drawing')) && seen.told.length === 2, seen);
  {
    const c = await b.newContext(); await c.addInitScript(FAKE); const p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message));
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, 'pairs/foldexample-b/preview.html'), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const fold = p.locator('details.bf-yes'), f = p.frames().find((x) => x.parentFrame()); await fold.locator('summary').focus();
    ok('an example is open to a screen reader while the focus is on a fold', !(await p.locator('iframe').evaluate((e) => e.inert)), 0);
    for (let n = 0; n < 40 && !(await f.evaluate(() => d.open)); n += 1) await p.waitForTimeout(50);
    await p.waitForTimeout(60); await p.keyboard.press('Enter'); await p.waitForTimeout(100);
    ok('an Enter on a fold opens it after an example opened a dialog', (await fold.evaluate((e) => e.open)) && (await f.evaluate(() => d.open && keys === 0)), await f.evaluate(() => keys));
    await c.close();
  }
  const g = await pair('wordless');
  same('a point without words is named by its id', [g.dead, g.news], [0, ['Changed since your last yes: x', 'New since your last yes: fresh-one']]);
  same('no errors', broken, []);

  await b.close(); console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
