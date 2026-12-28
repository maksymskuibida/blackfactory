// Uses an article with the kit as a reader would, in two versions, with a stand-in for the page's database and without one.
// Usage: node record/article.js FOLDER_1 FOLDER_2 SCRATCH_DIR     (the two built pages; needs Playwright)
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const scratch = process.argv[4];

/* The page's database as the page meets it, kept in the browser. */
const FAKE = () => {
  const all = () => JSON.parse(localStorage.getItem('fakedb') || '{}'), put = v => localStorage.setItem('fakedb', JSON.stringify(v));
  const subs = []; const snap = n => ({ metadata: { fromCache: false }, docs: Object.entries(all()[n] || {}).map(([id, d]) => ({ id, exists: true, data: () => d })) });
  const tell = n => subs.filter(s => s.n === n).forEach(s => s.f(snap(n)));
  const db = { collection: n => ({ onSnapshot: f => { subs.push({ n, f }); setTimeout(() => f(snap(n)), 30); }, doc: id => ({
    get: async () => ({ exists: !!(all()[n] || {})[id], data: () => (all()[n] || {})[id] }),
    set: async d => { const v = all(); (v[n] = v[n] || {})[id] = d; put(v); setTimeout(() => tell(n), 5); },
    update: async d => { const v = all(); if (!(v[n] || {})[id]) throw { code: 'invalid_argument' }; Object.assign(v[n][id], d); put(v); setTimeout(() => tell(n), 5); } }) }) };
  window.claude = { use: async n => n === 'db' ? db : null };
};

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};
(async () => {
  const b = await chromium.launch();
  for (const db of [true, false]) {
    const c = await b.newContext({ viewport: { width: 1280, height: 900 } }); let v = 1; const errs = [];
    await c.route('**/*', r => r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(process.argv[1 + v], 'preview.html'), 'utf8') }) : r.abort());
    if (db) await c.addInitScript(FAKE);
    const p = await c.newPage(); p.setDefaultTimeout(3000); p.on('pageerror', e => errs.push(e.message)); const open = async () => { await p.goto('http://x.test/'); await p.waitForTimeout(300); };
    const st = id => p.evaluate(i => bfKit.state(i), id), vis = id => p.locator(`[data-point="${id}"]`).isVisible(), prog = () => p.locator('.bf-progress').innerText();
    console.log(db ? 'with the database' : 'without a database'); await open();
    ok('8 unread', (await prog()).includes('0 of 8'), await prog());
    ok('saved word', (await p.locator('.bf-saved').innerText()) === (db ? 'Saved' : 'Kept only in this browser'), await p.locator('.bf-saved').innerText());
    await p.locator('[data-point="reminders"] >> .bf-open').click();
    ok('exact words', (await p.locator('.bf-words:visible').innerText()).includes('one day before the visit'), 0);
    if (db) await p.screenshot({ path: path.join(scratch, 'v1.png'), fullPage: true });
    await p.locator('.bf-words:visible >> text=Close').click();
    await p.locator('[data-point="reminders"] + .bf-words + .bf-acts, [data-point="reminders"] ~ .bf-acts').getByRole('button', { name: 'Read', exact: true }).first().click();
    ok('leaves at once', !(await vis('reminders')), 0);
    ok('undo shown', await p.locator('[data-kit="undo"] button').isVisible(), 0);
    await p.locator('[data-point="double-booking"] .bf-acts').getByRole('button', { name: 'Note' }).click();
    await p.locator('[data-point="double-booking"] textarea').fill('Is a minute enough? <b>');
    await p.waitForTimeout(900);
    await p.locator('[data-point="double-booking"] .bf-acts').getByRole('button', { name: 'Read', exact: true }).click();
    ok('stays with an unfinished note', await vis('double-booking'), 0);
    await p.getByRole('button', { name: 'Finish the note' }).click();
    ok('goes when finished', !(await vis('double-booking')), 0);
    await p.locator('a[href="#double-booking"]').last().click(); await p.waitForTimeout(600);
    ok('a link shows it', await vis('double-booking'), 0);
    ok('note text is text', (await p.locator('[data-point="double-booking"] .bf-note p').innerText()) === 'Is a minute enough? <b>', 0);
    await p.getByRole('button', { name: 'Back to where you were' }).click();
    await p.getByRole('button', { name: /Next question/ }).click(); await p.waitForTimeout(500);
    ok('at the question', await p.locator('[data-question="Q-3"]').isVisible(), 0);
    await p.evaluate(() => { document.querySelector('[data-question]').dataset.answer = 'picked'; }); await p.waitForTimeout(50);
    ok('picked', (await p.locator('[data-kit="next"]').innerText()).includes('1 picked and not sent'), await p.locator('[data-kit="next"]').innerText());
    await p.evaluate(() => { document.querySelector('[data-question]').dataset.answer = 'sent'; }); await p.waitForTimeout(50);
    const part = p.locator('[data-part="Desk"]'), ask = p.locator('[data-question="Q-4"]');
    ok('one more is open', (await p.locator('[data-kit="next"]').innerText()) === 'Next question, 1 open', await p.locator('[data-kit="next"]').innerText());
    await p.locator('[data-point="desk"] .bf-acts').getByRole('button', { name: 'Read', exact: true }).click();
    ok('a part with an open question beside its read points stays', !(await vis('desk')) && (await ask.isVisible()), 0);
    await p.locator('[data-kit="next"] button').click();
    ok('next leads to it', await ask.evaluate((e) => e === document.activeElement), 0);
    await ask.evaluate((e) => { e.dataset.answer = 'sent'; }); await p.locator('[data-kit="unread"] button').click(); await p.locator('[data-kit="unread"] button').click();
    ok('the part goes when nothing in it is left', !(await part.isVisible()), 0);
    await p.locator('a[href="#desk"]').first().click(); await p.waitForTimeout(100);
    ok('a link to its heading shows it', await p.locator('#desk').isVisible(), 0);
    const again = p.locator('[data-point="desk"] .bf-acts').getByRole('button', { name: 'Read', exact: true });
    await again.click(); await again.click();
    ok('and it leaves no empty heading behind', !(await part.isVisible()), 0);
    ok('none open', (await p.locator('[data-kit="next"]').innerText()) === 'No open question', 0);
    await p.locator('[data-point="old"] .bf-acts button').first().click();
    await p.locator('.bf-all > summary').click();await p.waitForTimeout(100);
    ok('everything', (await p.locator('.bf-all').innerText()).includes('Two people cannot book the same slot.'), 0);
    ok('no script ran', !(await p.evaluate(() => window.pwned)) && !(await p.locator('img').count()), 0);
    ok('text is there', (await p.locator('.bf-all').innerText()).includes('<img src=x onerror'), 0);
    await open(); ok('kept after reload', (await st('reminders')) === 'read' && (await prog()).includes('4 of 8'), await prog());
    ok('no news yet', !(await p.locator('[data-kit="news"]').innerText()).includes('last looked'), await p.locator('[data-kit="news"]').innerText());
    v = 2; await open();
    ok('changed', (await st('reminders')) === 'changed', await st('reminders'));
    ok('double booking still read', (await st('double-booking')) === 'read', await st('double-booking'));
    ok('coloured', (await p.locator('[data-point="reminders"] .bf-new').allInnerTexts()).join('|') === 'short|two days', await p.locator('[data-point="reminders"] .bf-new').allInnerTexts());
    ok('gone', (await p.locator('[data-point="reminders"] .bf-gone').allInnerTexts()).join('|') === 'one day', await p.locator('[data-point="reminders"] .bf-gone').allInnerTexts());
    const news = await p.locator('[data-kit="news"]').innerText();
    ok('news', /Changed since you last looked: People get/.test(news) && /New since you last looked: Old bookings stay for good/.test(news) && /No longer on the page/.test(news), news);
    ok('fold names its change', (await p.locator('[data-point="double-booking"] summary >> text=holds a change').count()) === 1, 0);
    await p.locator('[data-point="reminders"] .bf-open').click();
    ok('promise words coloured', (await p.locator('.bf-words:visible .bf-new').allInnerTexts()).join('|') === 'two days', await p.locator('.bf-words:visible').innerHTML());
    if (db) await p.screenshot({ path: path.join(scratch, 'v2.png'), fullPage: true });
    ok('an entry shown in a point is coloured', (await p.locator('[data-point="desk"] .bf-new').allInnerTexts()).join('|') === 'week' && (await p.locator('[data-point="desk"] .bf-gone').allInnerTexts()).join('|') === 'day', await p.locator('[data-point="desk"]').innerHTML());
    const ties = p.locator('[data-point="ties"]'), said = await ties.locator('.bf-before > summary').innerText();
    ok('what a point newly rests on is named, and what went', said === 'New here since you last looked: Q-4, D-4. No longer here since you last looked: D-5', said);
    ok('a new entry says that it is new', (await ties.locator('[data-entry="D-4"] .bf-other').innerText()) === 'new here since you last looked', 0);
    ok('a promise that changed in a closed fold is told on the fold', await ties.locator('summary', { hasText: 'Deeper' }).locator('.change').isVisible(), 0);
    ok('a changed drawing is told', (await p.locator('[data-point="drawing"] + .bf-tag').innerText()).startsWith('changed in a picture'), 0);
    ok('every changed point says what changed', await p.evaluate(() => [...document.querySelectorAll('[data-state=changed]')].every((e) => e.querySelector('.bf-new, .bf-gone, .bf-before, .bf-tag.look:not([hidden])') || e.nextElementSibling.matches('.bf-tag.look, .bf-before'))), 0);
    const rd = p.locator('[data-point="reminders"] ~ .bf-acts').getByRole('button', { name: 'Read', exact: true }).first();
    await rd.click(); await p.locator('[data-kit="undo"] button').click(); await p.waitForTimeout(400);
    ok('taking back keeps the change marks', (await st('reminders')) === 'changed' && (await p.locator('[data-point="reminders"] .bf-new').count()) === 2, await st('reminders'));
    await p.getByRole('button', { name: 'Show what changed' }).click();
    ok('marks off', !(await p.locator('del').first().isVisible()) && !(await p.locator('.bf-gone').first().isVisible()), 0);
    await open(); ok('the same after a reload', (await st('reminders')) === 'changed' && (await p.locator('[data-kit="news"]').innerText()) .includes('No longer'), await p.locator('[data-kit="news"]').innerText());
    await p.getByRole('button', { name: 'Unread only' }).click(); ok('all shown', await vis('double-booking'), 0);
    ok('no errors', !errs.length, errs);
    for (const [w, s, f] of [[1280, 'dark', 'd'], [390, 'light', 'pl'], [390, 'dark', 'pd']]) { await p.emulateMedia({ colorScheme: s }); await p.setViewportSize({ width: w, height: 844 }); await p.waitForTimeout(150); const over = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth); ok('no sideways scroll ' + w + s, over <= 0, over); if (db) { await p.screenshot({ path: path.join(scratch, f + '.png'), fullPage: true }); await p.evaluate(() => scrollTo(0, 700)); await p.waitForTimeout(100); await p.screenshot({ path: path.join(scratch, f + '-mid.png') }); await p.evaluate(() => scrollTo(0, 0)); } }
    await c.close();
  }
  await b.close(); console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
