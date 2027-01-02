// Reads articles in several versions as a reader would: the colour and the name of each change, and the switches.
// Usage: node record/versions.js SCRATCH_DIR     (the folder that versions.py fills; needs Playwright)
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const work = process.argv[2], ofEngine = process.argv[3] === 'engine';
let all = 0, bad = 0;
const ok = (what, good, seen) => { all += 1; if (!good) bad += 1; console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`); };
const same = (what, seen, wanted) => ok(what, JSON.stringify(seen) === JSON.stringify(wanted), seen);

(async () => {
  const b = await chromium.launch();
  const open = async (name, n, more = {}) => {
    const c = await b.newContext({ viewport: { width: 1000, height: 900 }, ...more }), errs = [];
    await c.route('**/*', (r) => (r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, name, `v${n}/page/preview.html`), 'utf8') }) : r.abort()));
    const p = await c.newPage(); p.setDefaultTimeout(3000); p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    const q = (id) => `[data-point="${id}"]`;
    return {
      p, c, errs,
      /* each mark that is in sight: + or -, its version and its words */
      marks: (id) => p.evaluate((s) => [...document.querySelectorAll(`${s} :is(ins, del)`)].filter((e) => !e.hasAttribute('data-off')).map((e) => { const x = e.cloneNode(true); x.querySelectorAll('.bf-sr').forEach((y) => y.remove()); return (e.localName === 'ins' ? '+' : '-') + (e.dataset.v ?? '?') + ' ' + x.textContent; }), q(id)),
      state: (id) => p.evaluate((s) => document.querySelector(`${s} .bf-state`).textContent, q(id)),
      shown: (id) => p.locator(q(id)).isVisible(),
      told: (id) => p.evaluate((s) => [...document.querySelectorAll(`${s} :is(.bf-told, .bf-before)`)].filter((e) => !e.hasAttribute('data-off')).map((e) => (e.querySelector('summary') || e).textContent), q(id)),
      legend: () => p.evaluate(() => [...document.querySelectorAll('.bf-legend button')].map((x) => `${x.getAttribute('aria-pressed') === 'true' ? 'on' : 'off'}: ${x.textContent}`)),
      turn: async (n) => { await p.locator('.bf-legend button', { hasText: n }).click(); await p.waitForTimeout(60); },
      /* the middle of a mark, which Playwright looks for in the words for a screen reader too */
      at: (sel) => p.evaluate((s) => { const e = document.querySelector(s); e.scrollIntoView({ block: 'center', behavior: 'instant' }); const x = e.getClientRects()[0]; return [x.x + x.width / 2, x.y + x.height / 2]; }, sel),
      end: async () => { same('no errors', errs, []); await c.close(); },
    };
  };

  /* What must never read as approved. The second version got the yes. */
  const blocks = async () => {
    console.log(`what came after the yes never reads as approved${ofEngine ? ', on the data that the engine wrote' : ''}`);
    const r = await open('blocks', 4), exact = async (id) => { await r.p.locator(`[data-point="${id}"] .bf-open`).click(); return r.p.evaluate((s) => [...document.querySelectorAll(`[data-point="${s}"] .bf-words .bf-bit`)].map((b) => { const t = b.cloneNode(true); t.querySelectorAll('.bf-sr').forEach((x) => x.remove()); return [[...t.querySelectorAll('ins, del')].map((e) => (e.localName === 'ins' ? '+' : '-') + e.dataset.v + ' ' + e.textContent.trim()), t.lastChild.textContent.replace(/\s+/g, ' ')]; }), id); };
    const middle = ['+3 We lend ladders to members. We sell it.'], plain = (l) => l.map((x) => x.replace(/\s+/g, ' ').trim());
    same('words that the last version took from the middle of new ones leave those behind them marked', plain(await r.marks('middle')), middle);
    const words = await exact('middle');
    same('the same in the exact words, and no word stands there twice', [words[0][0], (words[0][1].match(/We sell it/g) || []).length, (words[0][1].match(/We lend/g) || []).length], [middle, 1, 1]);
    const list = await r.p.evaluate(() => [[...document.querySelectorAll('[data-version]')].filter((e) => e.getClientRects().length).map((e) => e.textContent), [...document.querySelectorAll('.bf-gap')].filter((e) => e.textContent.includes('more from') && !e.hidden).map((e) => e.textContent)]);
    same('a decision whose words changed since the yes is not called approved', list, [['The shelf opens late. Version 2', 'Late is free. Version 3'], ['1 more from version 2, which you approved. Show']]);
    same('a promise on which a point newly rests is all new', (await exact('rests'))[0][0], ['+3 A tool is cleaned once a', '+4 week', '+3 by the desk.']);
    same('a promise of a new point that was edited again', [await r.state('newer'), (await exact('newer'))[0][0]], ['New in version 3. Only the exact words changed, in version 4', ['+3 A late member gets a', '+4 card', '+3 and pays nothing.']]);
    same('a point that was gone and came back shows what it said', [await r.state('returns'), await r.marks('returns')], ['Changed in version 4', ['-4 red', '+4 blue']]);
    ok('the news name the version in which a point came', (await r.p.locator('[data-kit="news"] > p').allInnerTexts()).some((x) => x === 'New since your last yes: Who is late pays nothing. (version 3)'), await r.p.locator('[data-kit="news"] > p').allInnerTexts());
    await r.end();
  };
  /* Chains of edits made by chance. What is not marked as new since the yes, with what is struck out since then, has to be the approved text, word for word and in order. */
  const byChance = async (name, n) => {
    const r = await open(name, n), of = (v, f) => JSON.parse(fs.readFileSync(path.join(work, name, f ? `v${v}/page/manifest.json` : `${v}.json`), 'utf8')), yes = of(n).versions_before.find((x) => x.yes).version, by = (l) => Object.fromEntries(l.map((x) => [x.id, x.text]));
    const old = of(yes, true), wrong = () => r.p.evaluate(({ yes, was, now, wasOf, nowOf }) => {
      const cut = (t) => t.match(/[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]/gu) || [], out = [], since = (e) => e.dataset.v.split(' ').some((v) => +v > yes);
      const holds = (e, before, text, name) => {
        const [then, here] = [e.cloneNode(true), e.cloneNode(true)]; [then, here].forEach((t) => t.querySelectorAll('.bf-sr, .bf-before, .bf-id-line').forEach((x) => x.remove()));
        here.querySelectorAll('del').forEach((x) => x.remove()); if (!here.textContent.trim()) return; /* an entry that the point no longer rests on */
        then.querySelectorAll('ins, del').forEach((x) => { x.replaceWith(since(x) === (x.localName === 'ins') ? ' ' : ` ${x.textContent} `); });
        if (cut(here.textContent).join(' ') !== cut(text).join(' ')) out.push([name, 'now', here.textContent]); if (cut(then.textContent).join(' ') !== cut(before).join(' ')) out.push([name, 'yes', then.textContent, before]);
      };
      document.querySelectorAll('[data-point^="p"]').forEach((e) => {
        const id = e.dataset.point, state = e.querySelector('.bf-state').textContent, fold = (x) => [...x.querySelectorAll('.bf-before')].some(since), p = e.querySelector('p');
        if (!(id in was)) { if (!state.includes('New in')) out.push([id, state]); return; }
        if (/pproved/.test(state) && was[id] !== now[id]) out.push([id, state]);
        if (!fold(e)) holds(p, was[id], now[id], id);
        const b = e.querySelector('.bf-open'); if (!b) return; if (b.getAttribute('aria-expanded') !== 'true') b.click();
        e.querySelectorAll('.bf-words > .bf-bit').forEach((x) => { const i = x.querySelector('.bf-id-line').textContent.split(' ')[1]; if (!x.textContent.includes('\u2026') && !fold(x) && b.getAttribute('aria-label').includes(i) && nowOf[i]) holds(x, [...x.querySelectorAll('ins')].some(since) && ![...x.querySelectorAll('ins')].some((y) => !since(y)) && cut([...x.querySelectorAll('ins')].map((y) => { const c = y.cloneNode(true); c.querySelector('.bf-sr').remove(); return c.textContent; }).join(' ')).length === cut(nowOf[i]).length ? '' : wasOf[i] || '', nowOf[i], `${id} ${i}`); });
      });
      return out.slice(0, 3);
    }, { yes, was: by(old.points), now: by(of(n, true).points), wasOf: Object.fromEntries(Object.entries(old.entries).map(([i, e]) => [i, e.text])), nowOf: by(of(n).sections[0].items) });
    same(`${name}, ${n} versions, version ${yes} approved: what has no mark is the approved text`, await wrong(), []);
    for (let i = await r.p.locator('.bf-legend button[aria-pressed="false"]').count(); i > 0; i -= 1) await r.p.locator('.bf-legend button[aria-pressed="false"]').first().click();
    same('and an approved version that is switched on takes nothing from that', await wrong(), []);
    await r.end();
  };
  const ended = async () => { await b.close(); console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`); process.exit(bad ? 1 : 0); };
  await blocks(); if (ofEngine) await ended();

  console.log('chains of edits by chance');
  for (const [k, n] of [[1, 3], [2, 4], [3, 5], [4, 4], [5, 5]]) await byChance(`chance${k}`, n);

  console.log('a choice from before the version that it names');
  {
    const c = await b.newContext(), p = await c.newPage();
    await c.route('**/*', (q) => q.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, 'four/v4/page/preview.html'), 'utf8') }));
    await c.addInitScript(() => localStorage.setItem('bf-article-page-view', JSON.stringify({ shown: { v_on: '2@2026-12-01T00:00:00.000Z', v_off: '3@2026-12-01T00:00:00.000Z 4@2030-01-01T00:00:00.000Z', v_at: '2026-12-01T00:00:00.000Z' } })));
    await p.goto('http://x.test/'); await p.waitForTimeout(150);
    same('counts for nothing, and a later one does', await p.evaluate(() => [...document.querySelectorAll('.bf-legend button')].map((x) => x.getAttribute('aria-pressed'))), ['false', 'true', 'false']); await c.close();
  }

  console.log('a yes on the page of the gate itself');
  let g = await open('chat', 4);
  ok('makes no article an approved one', (await g.legend()).every((x) => x.startsWith('on: ') && !x.includes('approved')), await g.legend());
  await g.end();

  console.log('four versions, the second approved');
  let r = await open('four', 4);
  const now = (await r.legend())[2];
  same('the legend names each version with its day, and the approved one is off', (await r.legend()).slice(0, 2), ['off: version 2, 12 December, approved', 'on: version 3, 13 December']);
  ok('the version of today has a day too, and never the word', /^on: version 4, \d+ \p{L}+( \d{4})?$/u.test(now), now);
  same('it reads as a sentence, with the two words below', [await r.p.locator('.bf-switches > span').innerText(), await r.p.locator('.bf-look').innerText()], ['Changes of', 'new words, words that are gone']);
  same('the marks are those against the yes, and the versions between them give the colour', await r.marks('keep'), ['-3 an evening', '+4 one week']);
  same('the state names the versions since the yes', await r.state('keep'), 'Changed in versions 3 and 4');
  same('the exact words of the same sentence are said in the state alone', [await r.state('same'), await r.told('same')], ['Only the exact words changed, in versions 3 and 4', []]);
  same('and so are those of a sentence that changed too', [await r.state('both'), await r.told('both')], ['Changed in version 4, exact words in versions 3 and 4', []]);
  same('a new point that changed later', [await r.state('came'), await r.marks('came')], ['New in version 3. Changed in version 4', []]);
  same('a drawing has no marks, and its state says it', [await r.state('drawn'), await r.marks('drawn'), await r.told('drawn')], ['Changed in version 4', [], ['Something changed in a picture, a drawing, an example or a part that a script fills.']]);
  same('mostly new: no marks, its version in the state and on the fold', [await r.state('anew'), await r.marks('anew'), await r.told('anew')], ['Changed in version 3', [], ['How it read before version 3']]);
  same('marks by hand take the version of their words', await r.marks('by-hand'), ['-3 five', '+3 six', '+4 at most']);
  same('what went and came back is as approved, and hidden', [await r.shown('back'), await r.state('back'), await r.marks('back')], [false, 'As approved', []]);
  same('what changed only with an approved version is hidden', await r.shown('early'), false);
  const list = () => r.p.evaluate(() => [document.querySelector('h2.n').textContent.trim(), [...document.querySelectorAll('[data-version]')].filter((e) => e.getClientRects().length).map((e) => e.textContent), [...document.querySelectorAll('.bf-gap')].filter((e) => e.textContent.includes('more from') && !e.hidden).map((e) => e.textContent)]);
  same('the list of decisions follows the switches', await list(), ['2 decisions', ['A clock. Version 3', 'A card. Version 4'], ['1 more from version 2, which you approved. Show']]);
  await r.p.locator('.bf-gap', { hasText: 'more from version 2' }).getByRole('button').click();
  same('and shows the others there', (await list())[0], '3 decisions');
  await r.p.locator('.bf-gap', { hasText: 'more from version 2' }).getByRole('button').click();
  const news = await r.p.locator('[data-kit="news"] > p').allInnerTexts();
  ok('the news name the version of each', news.some((x) => x.includes('We keep') || x.includes('A slot is kept (version 4)')) && news.some((x) => x === 'No longer on the page since your last yes: The list can be saved. (version 3)'), news);
  await r.turn('version 4');
  same('with 4 off nothing old comes back', [await r.marks('keep'), await r.p.evaluate(() => { const e = document.querySelector('[data-point="keep"] p').cloneNode(true); e.querySelectorAll('del, .bf-sr').forEach((x) => x.remove()); return e.textContent.replace(/\s+/g, ' ').slice(0, 24); })], [['-3 an evening'], 'We keep it for one week.']);
  same('its decision goes with it', await list(), ['1 decision', ['A clock. Version 3'], ['1 more from version 4. Show', '1 more from version 2, which you approved. Show']]);
  ok('the keyboard stays on the switch', await r.p.evaluate(() => document.activeElement.textContent.includes('version 4')), 0);
  await r.turn('version 2');
  same('an approved version that is on shows what came with it', [await r.shown('early'), await r.state('early'), await r.marks('early'), await r.marks('keep')], [true, 'Approved. Changed in version 2', ['-2 eight', '+2 nine'], ['-2 hour', '-3 an evening']]);
  same('and not what never changed', await r.shown('quiet'), false);
  await r.p.reload(); await r.p.waitForTimeout(150);
  same('the choice is kept', (await r.legend()).map((x) => x.split(':')[0]), ['on', 'on', 'off']);
  await r.p.getByRole('button', { name: 'Show what changed' }).click();
  same('one switch turns all off', [(await r.legend()).map((x) => x.split(':')[0]), await r.marks('keep')], [['off', 'off', 'off'], []]);
  await r.p.getByRole('button', { name: 'Show what changed' }).click();
  same('and on again those since the yes', (await r.legend()).map((x) => x.split(':')[0]), ['off', 'on', 'on']);
  await r.p.locator('[data-point="same"] .bf-open').click();
  const exact = await r.marks('same');
  ok('the exact words have the same colours', exact.some((x) => x.startsWith('+3')) && exact.some((x) => x.startsWith('+4')), exact);
  await r.p.mouse.move(...await r.at('[data-point="keep"] del[data-v="3"]')); await r.p.waitForTimeout(50);
  ok('a word says its version when the mouse is over it', /^Gone in version 3, \d+ /.test(await r.p.locator('.bf-tell').innerText()), 0);
  await r.p.mouse.move(2, 2); await r.p.waitForTimeout(50);
  same('and no longer', await r.p.locator('.bf-tell').isVisible(), false);
  await r.p.mouse.click(...await r.at('[data-point="keep"] ins[data-v="4"]'));
  ok('and on a press', /^New in version 4, \d+ /.test(await r.p.locator('.bf-tell').innerText()), 0);
  await r.p.keyboard.press('Escape'); same('Escape closes it', await r.p.locator('.bf-tell').isVisible(), false);
  same('and to a screen reader', await r.p.evaluate(() => [...document.querySelectorAll('[data-point="keep"] :is(ins, del):not([data-off]) .bf-sr')].map((e) => e.textContent.trim())), ['gone in version 3', 'new in version 4']);
  /* each colour as text on the ground of the page, and the words of the page on the tint of each */
  const contrast = () => r.p.evaluate(() => {
    const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }), over = (...l) => { c.clearRect(0, 0, 1, 1); l.forEach((x) => { c.fillStyle = x; c.fillRect(0, 0, 1, 1); }); return [...c.getImageData(0, 0, 1, 1).data].slice(0, 3); };
    const lum = (l) => l.map((x) => x / 255).map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4)).reduce((s, x, i) => s + x * [0.2126, 0.7152, 0.0722][i], 0), ratio = (x, y) => { const [h, l] = [lum(x), lum(y)].sort((p, q) => q - p); return (h + 0.05) / (l + 0.05); };
    const ground = getComputedStyle(document.body).backgroundColor, ink = getComputedStyle(document.body).color, out = [];
    for (let n = 0; n < 6; n += 1) { const d = document.createElement('del'), i = document.createElement('ins'); [d, i].forEach((e) => { e.dataset.v = n; e.className = `bf-v${n}`; document.body.append(e); }); out.push(ratio(over(ground, getComputedStyle(d).color), over(ground)), ratio(over(ground, getComputedStyle(i).backgroundColor, ink), over(ground, getComputedStyle(i).backgroundColor))); d.remove(); i.remove(); }
    return { ground: document.documentElement.dataset.ground, least: Math.min(...out) };
  });
  for (const [s, w] of [['light', 1000], ['dark', 1000], ['light', 390], ['dark', 390]]) {
    await r.p.emulateMedia({ colorScheme: s }); await r.p.setViewportSize({ width: w, height: 844 }); await r.p.waitForTimeout(80);
    const x = await contrast(), over = await r.p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    ok(`${s} ${w}: a contrast of 4.5 to 1 or more, and no sideways scroll`, x.ground === s && x.least >= 4.5 && over <= 0, { ...x, over });
    await r.p.screenshot({ path: path.join(work, `four-${w}-${s}.png`), fullPage: true });
  }
  await r.end();

  console.log('a tap');
  r = await open('four', 4, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
  await r.p.touchscreen.tap(...await r.at('[data-point="keep"] ins[data-v="4"]'));
  ok('tells the version', (await r.p.locator('.bf-tell').innerText()).startsWith('New in version 4'), 0);
  await r.end();

  console.log('no yes yet');
  r = await open('no-yes', 3);
  same('every version is on', (await r.legend()).map((x) => x.replace(/,.*/, '')), ['on: version 2', 'on: version 3']);
  same('the marks are by version, also for who never saw the first', [await r.marks('x'), await r.state('x')], [['+2 and Tuesday', '+3 , also late'], 'Unread. Changed in versions 2 and 3']);
  ok('and nothing is said of a yes', !(await r.p.locator('body').innerText()).includes('your last yes'), 0);
  await r.end();

  console.log('the first version');
  r = await open('no-yes', 1);
  same('has no legend, no marks and no version', [await r.legend(), await r.marks('x'), await r.state('x')], [[], [], 'Unread']);
  await r.end();

  console.log('an article without a place for the legend');
  r = await open('no-place', 2);
  same('has it below the first heading', await r.p.locator('h1 + .bf-legend button').count(), 1);
  await r.end();

  console.log('eight versions, and only five before the last are listed');
  r = await open('many', 8);
  same('what came before them is one', (await r.legend()).map((x) => x.replace(/,.*/, '')), ['on: the time before version 4', 'on: version 4', 'on: version 5', 'on: version 6', 'on: version 7', 'on: version 8']);
  const many = await r.marks('x');
  ok('each word has its version, from before the first', many.some((x) => x.startsWith('+0 and Tuesday')), many);
  ok('to the last', many.includes('+8 or letter') && many.includes('+5 very') && many.includes('+4 at night'), many);
  same('no two look alike', await r.p.evaluate(() => { const l = [...document.querySelectorAll('.bf-legend .bf-ver')].map((e) => getComputedStyle(e).textDecorationColor); return l.length - new Set(l).size; }), 0);
  same('the state says it', await r.state('x'), 'Changed before version 4. Changed in versions 4, 5, 6, 7 and 8');
  await r.end();

  console.log('a version whose text was not kept');
  r = await open('gap', 4);
  same('counts for the next one that is known', [(await r.legend()).map((x) => x.replace(/,.*/, '')), (await r.marks('x'))[0]], [['on: version 3', 'on: version 4'], '+3 and Tuesday, also late']);
  await r.end();

  console.log('tables');
  r = await open('screen', 4);
  const before = () => r.p.evaluate(() => [...document.querySelectorAll('[data-point="x"] .bf-before')].map((e) => [e.dataset.v, e.hasAttribute('data-off'), e.querySelector('summary').textContent, e.querySelector('p').textContent.split(' The desk')[0]]));
  const was = [['3 4', false, 'How it read before version 3', 'The week 1 2 17 taken free 18 taken taken'], ['2', true, 'How it read before version 2', 'The week 1 2 17 free free 18 taken free']];
  same('a table in which cells changed stands plain, and what it said before stands in a fold of its version', [await r.state('x'), await r.p.locator('[data-point="x"] :is(ins, del)').count(), await before()], ['Changed in versions 3 and 4', 0, was]);
  await r.p.screenshot({ path: path.join(work, 'screen.png'), fullPage: true }); await r.end();
  r = await open('some-by-hand', 2);
  same('where the writer marked only some cells, the fold beside the marks names its version', [await r.marks('x'), await before()], [['-2 taken', '+2 Anna K.'], [['2', false, 'How it read before version 2', was[0][3]]]]);
  await r.end();
  /* What the cells of the approved article held is read from its own page. A struck word stands in the cell that held it, or the point has no mark since the yes and the fold holds all of the approved words. */
  let marked = 0, folds = 0; const torn = [];
  for (let k = 1; k < 25; k += 1) {
    const n = 2 + k % 3, yes = 1 + k % 2; if (yes >= n) continue;
    const t = await open(`table${k}`, n), at = (v) => path.join(work, `table${k}`, v), old = JSON.parse(fs.readFileSync(at(`v${yes}/page/manifest.json`), 'utf8')).points.find((x) => x.id === 'x').text, now = JSON.parse(fs.readFileSync(at(`v${n}/page/manifest.json`), 'utf8')).points.find((x) => x.id === 'x').text;
    for (let i = await t.p.locator('.bf-legend button[aria-pressed="false"]').count(); i > 0; i -= 1) await t.p.locator('.bf-legend button[aria-pressed="false"]').first().click();
    const got = await t.p.evaluate(({ html, yes }) => {
      const flat = (s) => s.replace(/\s+/g, '').trim(), e = document.querySelector('[data-point="x"]'), page = new DOMParser().parseFromString(html, 'text/html').querySelector('[data-point="x"]');
      const c = e.cloneNode(true), since = (x) => x.dataset.v.split(' ').some((v) => +v > yes); c.querySelectorAll('.bf-sr').forEach((x) => x.remove());
      const fold = [...c.querySelectorAll('.bf-before')].filter(since).map((x) => x.querySelector('p').textContent), marks = [...c.querySelectorAll('ins, del')].filter(since).length;
      c.querySelectorAll('ins, del').forEach((x) => x.replaceWith(since(x) === (x.localName === 'ins') ? ' ' : x.textContent));
      const parts = (x) => [...x.querySelectorAll('td, p:not([data-bf], [data-bf] *)')].map((y) => flat(y.textContent)); return { fold, marks, then: parts(c), was: parts(page) };
    }, { html: fs.readFileSync(at(`${yes}.html`), 'utf8'), yes });
    const right = got.fold.length ? got.marks === 0 && got.fold.length === 1 && got.fold[0] === old : JSON.stringify(got.then) === JSON.stringify(got.was);
    if (got.fold.length) folds += 1; else if (got.marks) marked += 1;
    if (!right && !(old === now)) torn.push([k, got]); if (t.errs.length) torn.push([k, t.errs]); await t.c.close();
  }
  same('in tables of two and three columns each gone word stands in its own cell or in the fold', torn.slice(0, 2), []);
  ok('and both ways came up', marked > 1 && folds > 5, [marked, folds]);

  console.log('sentences that were turned around');
  r = await open('turned', 3);
  same('words that are gone keep their distance', await r.p.evaluate(() => { const d = [...document.querySelectorAll('[data-point="y"] del')].pop(); return [d.classList.contains('bf-apart'), d.classList.contains('bf-close')]; }), [true, true]);
  same('the text is the one of today', await r.p.evaluate(() => { const e = document.querySelector('[data-point="x"] p').cloneNode(true); e.querySelectorAll('del, .bf-sr').forEach((x) => x.remove()); return e.textContent; }), 'You see the day on which it is due, the picture of the tool and its name.');
  ok('with marks of both versions', new Set((await r.marks('x')).map((x) => x[1])).size === 2, await r.marks('x'));
  await r.end();

  console.log('the same word again beside itself');
  r = await open('gone', 3);
  await r.p.locator('[data-point="x"] .bf-open').click();
  const gone = await r.p.evaluate(() => { const e = document.querySelector('[data-point="x"]'); return [[...e.querySelectorAll('.bf-entry, .bf-words')].reduce((n, x) => n + x.textContent.split('The clock stays.').length - 1, 0), e.querySelectorAll('.bf-words del').length]; });
  same('a promise that is gone stands once in its point, with the version in which it went', [gone, await r.state('x')], [[1, 0], 'Changed in version 2, exact words too']);
  await r.end();
  r = await open('twice', 3);
  same('nobody can tell which came first, so both are of the last', await r.marks('x'), ['+3 late late']);
  await r.end();
  await ended();
})().catch((e) => { console.log(`  FAIL  ${e.message}`); process.exit(1); });
