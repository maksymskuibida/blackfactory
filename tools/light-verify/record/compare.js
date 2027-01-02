// Reads an article after a yes, as a reader would who gave it: the marks since the yes, and the state of each point.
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
      /* the words of each mark of a point, in the order of the page, + new and - gone, without the word that only a screen reader gets */
      marks: (id) => p.evaluate((i) => [...document.querySelectorAll(`[data-point="${i}"] :is(ins, del)`)].map((e) => { const c = e.cloneNode(true); c.querySelectorAll('.bf-sr').forEach((x) => x.remove()); return (e.localName === 'ins' ? '+' : '-') + c.textContent; }), id),
      says: (id) => p.evaluate((i) => { const e = document.querySelector(`[data-point="${i}"]`); return (e.querySelector('.bf-state') || e.nextElementSibling.querySelector('.bf-state') || { textContent: '' }).textContent; }, id),
      after: (id) => p.evaluate((i) => { const e = document.querySelector(`[data-point="${i}"]`); const l = [...e.querySelectorAll('.bf-told, .bf-before')]; for (let n = e.nextElementSibling; n && n.hasAttribute('data-bf'); n = n.nextElementSibling) if (n.matches('.bf-told, .bf-before')) l.push(n); return l.map((x) => (x.querySelector('summary') || x).textContent); }, id),
      news: () => p.locator('[data-kit="news"] > p').allInnerTexts(),
    };
  };

  console.log('a reader who never opened the earlier article');
  let r = await reader(); await r.open(2);
  same('changed words are marked where they stand', await r.marks('reminder'), ['+short', '-one day', '+two days']);
  same('what the writer marked stays, and only the rest is added', await r.marks('keep'), ['-an hour', '+ten minutes', '-Nothing', '+A clock']);
  same('nothing on a point that did not change', [await r.marks('same'), await r.after('same')], [[], []]);
  same('a promise shown in a point is marked in its own words', (await r.marks('rests')).slice(0, 3), ['-one day', '+two', '+ days']);
  same('a sentence that stayed says what changed in the exact words', await r.after('rests'), ['The sentence is the same. What changed in the exact words:The clock  gone stays new runs down on the screen.']);
  await r.at('rests').locator('.bf-open').click();
  same('and its exact words open with the changed ones, and the whole text one press further', [(await r.marks('rests')).slice(5), await r.p.locator('.bf-words:visible summary').allInnerTexts()], [['-stays', '+runs down'], ['The whole text']]);
  same('more than half is new: the earlier words in a fold', [await r.marks('rewritten'), await r.after('rewritten')], [[], ['How it read before']]);
  same('a drawing that changed is told', (await r.after('drawing')).map((x) => x.slice(0, 30)), ['Something changed in a picture']);
  same('a new point says so, and stands plain', [await r.says('phone'), await r.marks('phone'), await r.after('phone')], ['New', [], []]);
  same('what stands as it was at the yes counts as seen', [await r.state('same'), await r.at('same').isVisible(), await r.p.evaluate(() => JSON.parse(localStorage.getItem('fakedb') || '{}').marks || 0)], ['read', false, 0]);
  same('a changed point says only that', await r.says('reminder'), 'Changed');
  same('the legend is one line', await r.p.locator('.bf-key').innerText(), 'New words, words that are gone.');
  same('also where the writer marked all of it', [await r.says('whole'), await r.marks('whole'), await r.after('whole')], ['New', [], []]);
  ok('a closed fold names the change in it', await r.p.locator('summary', { hasText: 'Deeper' }).locator('.bf-holds').isVisible(), 0);
  const news = await r.news();
  ok('the news name what is changed, new and gone since the yes', news.length === 4 && news[0].startsWith('Changed since your last yes: A visit') && news[1] === 'New since your last yes: The desk calls who has no phone., Text for the blind is there.' && news[2] === 'No longer on the page since your last yes: The list can be saved as a file., Colours of the desk', news);
  ok('and nothing of a last look', !news.join().includes('last looked'), news);
  await r.p.getByRole('button', { name: 'Show what changed' }).click();
  ok('one switch hides them all', await r.p.evaluate(() => [...document.querySelectorAll('del, .bf-told, .bf-before')].every((e) => !e.getClientRects().length) && getComputedStyle(document.querySelector('ins')).textDecorationLine === 'none'), 0);
  same('no errors', r.errs, []); await r.c.close();

  console.log('a reader who marked the approved article as read');
  r = await reader(); await r.open(1);
  same('no marks on the first article', [await r.p.locator('ins, del, .bf-told, .bf-before').count(), await r.news()], [0, []]);
  const points = ['reminder', 'keep', 'both', 'same', 'rests', 'rewritten', 'drawing', 'export', 'colours'];
  for (const id of points) await r.read(id);
  await r.p.waitForTimeout(200); await r.open(2);
  same('only what changed comes back', await Promise.all(['reminder', 'keep', 'both', 'same', 'rests', 'rewritten', 'drawing'].map(r.state)), ['changed', 'changed', 'changed', 'read', 'changed', 'changed', 'changed']);
  same('there is one kind of mark, and it is against the yes', [await r.marks('both'), await r.says('both')], [['-eight', '+nine'], 'Changed']);
  const two = await r.news();
  ok('and one kind of news', two.length === 4 && !two.join().includes('last looked'), two);
  await r.p.screenshot({ path: path.join(work, 'both.png'), fullPage: true });
  await r.read('both'); await r.p.waitForTimeout(100);
  same('the mark stays once it is read', [await r.state('both'), await r.marks('both')], ['read', ['-eight', '+nine']]);
  await r.p.waitForTimeout(200); await r.open(3);
  same('a later change is marked against the yes too, and the state says that it changed again', [await r.state('both'), await r.marks('both'), await r.says('both')], ['changed', ['-eight', '+nine', '-noon', '+one'], 'Changed again since you read it']);
  await r.p.waitForTimeout(100);
  const x = await r.p.evaluate(() => { const e = document.querySelector('[data-point="both"] p'); return e.textContent.replace(/\s+/g, ' '); });
  same('no word stands there twice', x, 'The desk opens at gone eight new nine and closes at gone noon new one on every working day of the week.');
  for (const [w, s] of [[1000, 'light'], [1000, 'dark'], [390, 'light'], [390, 'dark']]) {
    await r.p.emulateMedia({ colorScheme: s }); await r.p.setViewportSize({ width: w, height: 844 }); await r.p.waitForTimeout(100);
    const over = await r.p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    ok(`no sideways scroll ${w} ${s}`, over <= 0, over);
    await r.p.screenshot({ path: path.join(work, `three-${w}-${s}.png`), fullPage: true });
  }
  same('no errors', r.errs, []); await r.c.close();

  console.log('a point that is new since the yes, read and then changed');
  r = await reader(); await r.open(2); await r.read('phone'); await r.p.waitForTimeout(200); await r.open(3);
  same('it stands as read while it is the same', [await r.state('phone'), await r.marks('phone')], ['read', []]);
  await r.open(7);
  same('a later change is marked against what was read', [await r.state('phone'), await r.says('phone'), await r.marks('phone')], ['changed', 'Changed again since you read it', ['-calls', '+writes to']]);
  await r.read('phone'); await r.p.waitForTimeout(100);
  same('and the marks go once that is read', [await r.state('phone'), await r.marks('phone')], ['read', []]);
  same('no errors', r.errs, []); await r.c.close();

  console.log('an article with no place for the news');
  r = await reader(); await r.open(4);
  same('what is gone stands below the first heading', await r.p.locator('h1 + p.bf-news').innerText(), 'No longer on the page since your last yes: The list can be saved as a file., Colours of the desk');
  same('no errors', r.errs, []); await r.c.close();

  console.log('an article after a yes that it cannot be compared with');
  for (const [n, where, why] of [[5, '[data-kit="news"] > p', 'no article of this gate was recorded when you gave it.'], [6, 'h1 + p.bf-news', 'what stood on the article then was not kept.']]) {
    r = await reader(); await r.open(n);
    same('it says so in one line, and why', await r.p.locator(where).allInnerTexts(), [`This page cannot be compared with your last yes: ${why}`]);
    same('and marks nothing', [await r.p.locator('ins, del, .bf-told, .bf-before').count(), r.errs], [0, []]); await r.c.close();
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
      const e = document.querySelector('[data-point="x"]'), near = [...e.querySelectorAll('.bf-told, .bf-before')]; for (let n = e.nextElementSibling; n && n.hasAttribute('data-bf'); n = n.nextElementSibling) if (n.matches('.bf-told, .bf-before')) near.push(n);
      return { marks: [...e.querySelectorAll('ins, del')].map((x) => { const c = x.cloneNode(true); c.querySelectorAll('.bf-sr').forEach((y) => y.remove()); return (x.localName === 'ins' ? '+' : '-') + c.textContent; }), told: near.filter((x) => !x.hidden).map((x) => (x.querySelector('summary') || x).textContent.slice(0, 34)), state: bfKit.state('x'),
        news: [...document.querySelectorAll('[data-kit="news"] > p')].map((x) => x.textContent), dead: [...document.querySelectorAll('[data-kit="news"] a')].filter((x) => !x.textContent.trim()).length };
    });
    await c.close(); return got;
  };
  const told = async (what, name, marks, by = []) => { const g = await pair(name); same(what, [g.marks, g.told], [marks, by]); return g; };
  const fold = ['How it read before'];
  await told('a table in which cells changed stands plain, with its earlier words in a fold', 'cells', [], fold);
  await told('so does one in which words within a cell changed', 'cells2', [], fold);
  await told('a cell that is all new has its earlier words in the fold', 'cells3', [], fold);
  await told('so has a table with a row more', 'rowcame', [], fold);
  await told('and one with a row less', 'rowwent', [], fold);
  await told('a sentence beside a table that stayed is marked', 'beside', ['-day', '+week']);
  await told('a table with two rows that begin alike, and the first one goes', 'alike', [], fold);
  await told('a changed sentence is not marked where the gone word could be one of the table', 'after', [], fold);
  await told('cells that the writer marked by hand need nothing more', 'byhand', ['-taken', '+Anna K.']);
  await told('and where the writer left one out the fold has it', 'somebyhand', ['-taken', '+Anna K.'], fold);
  await told('a point that is a row of a table', 'row', [], fold);
  await told('the words of a last cell never stand struck out in the text beside the table', 'lastcell', [], fold);
  await told('nor do those of a table that is gone as a whole', 'tablewent', [], fold);
  await told('an earlier article that does not say what stood in its table is read as before', 'tablewentold', ['-17 Press']);
  await told('a word that went from the text beside a table is marked', 'textwent', ['-day']);
  for (const name of ['lastcell', 'tablewent']) { const g = await pair(name, true); same(`the same for who read the earlier one (${name})`, [g.marks, g.told], [[], fold]); }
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
  await told('words in a drawing are told at the point', 'svg', [], ['Something changed in a picture, a ']);
  await told('also when they are only gone', 'svgmid', [], ['Something changed in a picture, a ']);
  await told('words gone from the end of a drawing are marked beside it', 'svggone', ['-one']);
  for (const name of ['svg', 'svgmid']) { const g = await pair(name, true); same(`once, also for who read the earlier one (${name})`, g.told.length, 1); }
  await told('an example that changed is told at the point', 'example', [], ['Something changed in a picture, a ']);
  await told('one that did not is not, beside words that changed', 'besideexample', ['-eight', '+nine']);
  const seen = await pair('example', true);
  ok('once, also for who read the earlier one', seen.state === 'changed' && seen.told.length === 1, seen);
  {
    const c = await b.newContext(); await c.addInitScript(FAKE); const p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message));
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, 'pairs/foldexample-b/preview.html'), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const fold = p.locator('details.bf-before'), f = p.frames().find((x) => x.parentFrame()); await fold.locator('summary').focus();
    ok('an example is open to a screen reader while the focus is on a fold', !(await p.locator('iframe').evaluate((e) => e.inert)), 0);
    for (let n = 0; n < 40 && !(await f.evaluate(() => d.open)); n += 1) await p.waitForTimeout(50);
    await p.waitForTimeout(60); await p.keyboard.press('Enter'); await p.waitForTimeout(100);
    ok('an Enter on a fold opens it after an example opened a dialog', (await fold.evaluate((e) => e.open)) && (await f.evaluate(() => d.open && keys === 0)), await f.evaluate(() => keys));
    await c.close();
  }
  await told('a promise that changed is told also where another sentence changed', 'bothways', ['-eight', '+nine'], ['The exact words changed too.']);
  await told('a fix is not told there', 'bothfix', ['-eight', '+nine']);
  await told('nor where no promise of the point changed', 'onlysentence', ['-eight', '+nine']);
  for (const [name, what, wanted] of [
    ['gone', 'a promise that is gone stands once in its point, as the entry that says so, and no button opens it again', { said: 1, struck: 0, entry: 1, opens: 0 }],
    ['gonefold', 'also with the entry in a fold, and the button opens what the point rests on still', { said: 1, struck: 0, entry: 1, opens: 1 }],
    ['goneelse', 'where the entry stands in another point, the exact words strike it out', { said: 1, struck: 1, entry: 0, opens: 1 }]]) {
    const c = await b.newContext(), p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message));
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `pairs/${name}-b/preview.html`), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const x = p.locator('[data-point="x"]'), opens = await x.locator('.bf-open').count(), line = await x.locator('.bf-told').count(); if (opens) await x.locator('.bf-open').click();
    const got = await x.evaluate((e) => ({ said: [...e.querySelectorAll('.bf-entry, .bf-words')].reduce((n, y) => n + y.textContent.split('The clock stays on the screen.').length - 1, 0), struck: e.querySelectorAll('.bf-words del').length, entry: (e.textContent.match(/P-3 is gone since you last approved\.\s*Approved text: The clock stays/g) || []).length }));
    same(what, { ...got, opens }, wanted); same(`and the point says that it changed (${name}, ${line} lines)`, await p.evaluate(() => bfKit.state('x')), 'changed');
    await x.screenshot({ path: path.join(work, `${name}.png`) }); await c.close();
  }
  const hidden = fs.readdirSync(path.join(work, 'pairs')).filter((x) => /^hidden-.*-b$/.test(x)); same('five ways to hide an entry were built', hidden.length, 5);
  for (const name of hidden) {
    const c = await b.newContext(), p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message));
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `pairs/${name}/preview.html`), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const open = p.locator('[data-point="x"] .bf-open'), n = await open.count(); if (n) await open.click();
    same(`an entry that a style hides does not stand in for the words that are gone (${name})`, [n, (await p.locator('[data-point="x"] .bf-words del').allInnerTexts()).map((t) => t.includes('The clock stays on the screen.'))], [1, [true]]); await c.close();
  }
  for (const name of ['foldrewritten', 'foldnew', 'foldsame']) {
    const c = await b.newContext(), p = await c.newPage();
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `pairs/${name}-b/preview.html`), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    same(`a closed fold and what changed in it (${name})`, await p.locator('details:has([data-point="x"]) > summary .bf-holds').count(), name === 'foldsame' ? 0 : 1); await c.close();
  }
  const g = await pair('wordless');
  same('a point without words is named by its id', [g.dead, g.news], [0, ['Changed since your last yes: x', 'New since your last yes: fresh-one']]);

  console.log('the page of a finished work, on a phone');
  for (const [name, link] of [['article', 1], ['without', 0]]) {
    const c = await b.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 }), p = await c.newPage(); p.on('pageerror', (e) => broken.push(e.message));
    await c.route('**/*', (z) => (z.request().url() === 'http://x.test/' ? z.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, `final/${name}/preview.html`), 'utf8') }) : z.abort()));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const part = p.locator('[data-part="What changed"]'), fold = part.locator('details.bf-exact'), links = part.locator('.bf-design a');
    same(`five sentences, one closed fold and ${link ? 'the link to' : 'no link, without an article of'} the design (${name})`, [await part.locator('li').count(), await fold.count(), await fold.evaluate((e) => e.open), await links.evaluateAll((l) => l.map((a) => a.href))],
      [5, 1, false, link ? ['https://example.com/pages/design'] : []]);
    await part.screenshot({ path: path.join(work, `final-${name}.png`) });
    await fold.locator('summary').first().click(); await fold.locator('.bf-edit').first().waitFor();
    const ids = await fold.locator('.bf-edit .bf-edit-name .bf-id-line').allInnerTexts();
    same(`the fold holds all 20 edits, each once (${name})`, [ids.length, new Set(ids).size], [20, 20]);
    ok(`nothing is wider than the phone (${name})`, await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), await p.evaluate(() => document.documentElement.scrollWidth));
    await part.screenshot({ path: path.join(work, `final-${name}-open.png`) }); await c.close();
  }
  same('no errors', broken, []);

  await b.close(); console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
