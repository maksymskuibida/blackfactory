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
    /* the words of the marks, without the word that only a screen reader gets */
    const marked = s => p.evaluate(q => [...document.querySelectorAll(q)].map(e => { const c = e.cloneNode(true); c.querySelectorAll('.bf-sr').forEach(x => x.remove()); return c.textContent; }).join('|'), s);
    const st = id => p.evaluate(i => bfKit.state(i), id), vis = id => p.locator(`[data-point="${id}"]`).isVisible(), prog = () => p.locator('.bf-progress').innerText();
    console.log(db ? 'with the database' : 'without a database'); await open();
    ok('8 unread', (await prog()).includes('8 of 8 to read'), await prog());
    ok('saved word', (await p.locator('.bf-saved:visible').allInnerTexts()).join('|') === (db ? 'Saved' : 'Kept only in this browser'), await p.locator('.bf-saved:visible').allInnerTexts());
    await p.locator('[data-point="reminders"] + .bf-acts .bf-open').click();
    ok('exact words', (await p.locator('.bf-words:visible').innerText()).includes('one day before the visit'), 0);
    if (db) await p.screenshot({ path: path.join(scratch, 'v1.png'), fullPage: true });
    await p.locator('.bf-words:visible >> text=Close').click();
    await p.locator('[data-point="reminders"] + .bf-acts').getByRole('button', { name: 'Read', exact: true }).first().click();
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
    ok('the part stays with its heading, and says what it hides', (await part.innerText()).includes('1 point here is read. Show') && !(await vis('desk')), await part.innerText());
    await p.locator('a[href="#desk"]').first().click(); await p.waitForTimeout(100);
    ok('a link to its heading shows it', await p.locator('#desk').isVisible(), 0);
    const again = p.locator('[data-point="desk"] .bf-acts').getByRole('button', { name: 'Read', exact: true });
    await again.click(); await again.click();
    ok('and the line comes back when it is read again', (await part.innerText()).includes('1 point here is read. Show'), await part.innerText());
    ok('none open', (await p.locator('[data-kit="next"]').innerText()) === 'No open question', 0);
    await p.locator('[data-point="old"] .bf-acts button').first().click();
    await p.locator('.bf-all > summary').click();await p.waitForTimeout(100);
    ok('everything', (await p.locator('.bf-all').innerText()).includes('Two people cannot book the same slot.'), 0);
    ok('no script ran', !(await p.evaluate(() => window.pwned)) && !(await p.locator('img').count()), 0);
    ok('text is there', (await p.locator('.bf-all').innerText()).includes('<img src=x onerror'), 0);
    await open(); ok('kept after reload', (await st('reminders')) === 'read' && (await prog()).includes('4 of 8 to read'), await prog());
    ok('no news yet', !(await p.locator('[data-kit="news"]').innerText()).includes('last looked'), await p.locator('[data-kit="news"]').innerText());
    v = 2; await open();
    ok('changed', (await st('reminders')) === 'changed', await st('reminders'));
    ok('double booking still read', (await st('double-booking')) === 'read', await st('double-booking'));
    ok('coloured', (await marked('[data-point="reminders"] ins')) === 'short|two days', await marked('[data-point="reminders"] ins'));
    ok('gone', (await marked('[data-point="reminders"] del')) === 'one day', await marked('[data-point="reminders"] del'));
    const news = await p.locator('[data-kit="news"]').innerText();
    ok('news', /Changed since you last looked: People get/.test(news) && /New since you last looked: Old bookings stay for good/.test(news) && /No longer on the page/.test(news), news);
    ok('fold names its change', (await p.locator('[data-point="double-booking"] summary >> text=changed inside').count()) === 1, 0);
    await p.locator('[data-point="reminders"] ~ .bf-acts .bf-open').first().click();
    ok('promise words coloured', (await marked('.bf-words:not([hidden]) ins')) === 'two days' && (await p.locator('.bf-words:visible summary', { hasText: 'The whole text' }).count()) === 1, await p.locator('.bf-words:visible').innerHTML());
    if (db) await p.screenshot({ path: path.join(scratch, 'v2.png'), fullPage: true });
    ok('an entry shown in a point is coloured', (await marked('[data-point="desk"] ins')) === 'week' && (await marked('[data-point="desk"] del')) === 'day', await p.locator('[data-point="desk"]').innerHTML());
    const ties = p.locator('[data-point="ties"]'), said = await ties.locator('.bf-told').innerText();
    ok('a sentence that stayed says so, and shows the words that came and went under it', said.startsWith('The sentence is the same. What changed in the exact words:') && (await marked('[data-point="ties"] .bf-told ins')) === 'two days|Who may open it?' && (await marked('[data-point="ties"] .bf-told del')) === 'one day|The desk sees a day at once.', said);
    ok('each mark says its word to who cannot see it', await p.evaluate(() => [...document.querySelectorAll('ins, del')].filter((e) => !e.closest('.bf-key')).every((e) => e.querySelector(':scope > .bf-sr').textContent.trim() === (e.localName === 'ins' ? 'new' : 'gone'))), 0);
    ok('the session that wrote an entry stands only in the fold with everything', !/session 1234/.test(await p.locator('[data-point="history"]').innerText()) && /agent a of session 1234/.test(await (async () => { await p.locator('.bf-all > summary').click(); await p.waitForTimeout(100); const t = await p.locator('.bf-all').innerText(); await p.locator('.bf-all > summary').first().click(); return t; })()), 0);
    ok('a changed drawing is told', (await p.locator('[data-point="drawing"] + .bf-told').innerText()).startsWith('Something changed in a picture'), 0);
    ok('every changed point says what changed', await p.evaluate(() => [...document.querySelectorAll('[data-state=changed]')].every((e) => e.querySelector('ins, del, .bf-before, .bf-told') || e.nextElementSibling.matches('.bf-told, .bf-before'))), 0);
    const rd = p.locator('[data-point="reminders"] ~ .bf-acts').getByRole('button', { name: 'Read', exact: true }).first();
    await rd.click(); await p.locator('[data-kit="undo"] button').click(); await p.waitForTimeout(400);
    ok('taking back keeps the change marks', (await st('reminders')) === 'changed' && (await p.locator('[data-point="reminders"] ins').count()) === 2, await st('reminders'));
    await p.getByRole('button', { name: 'Show what changed' }).click();
    ok('marks off', !(await p.locator('del').first().isVisible()), 0);
    await open(); ok('the same after a reload', (await st('reminders')) === 'changed' && (await p.locator('[data-kit="news"]').innerText()) .includes('No longer'), await p.locator('[data-kit="news"]').innerText());
    await p.getByRole('button', { name: 'Unread only' }).click(); ok('all shown', await vis('double-booking'), 0);
    ok('no errors', !errs.length, errs);
    for (const [w, s, f] of [[1280, 'dark', 'd'], [390, 'light', 'pl'], [390, 'dark', 'pd']]) { await p.emulateMedia({ colorScheme: s }); await p.setViewportSize({ width: w, height: 844 }); await p.waitForTimeout(150); const over = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth); ok('no sideways scroll ' + w + s, over <= 0, over); if (db) { await p.screenshot({ path: path.join(scratch, f + '.png'), fullPage: true }); await p.evaluate(() => scrollTo(0, 700)); await p.waitForTimeout(100); await p.screenshot({ path: path.join(scratch, f + '-mid.png') }); await p.evaluate(() => scrollTo(0, 0)); } }
    /* the last size is a phone: where the marks are kept is no line of the bar there, and one press away when there is no database */
    const kept = () => p.locator('.bf-saved:visible').allInnerTexts(); await open(); const before = await kept(); await p.getByRole('button', { name: 'More', exact: true }).click();
    ok('on a phone it is said behind More', !before.length && (await kept()).join('|') === (db ? '' : 'Kept only in this browser'), [before, await kept()]);
    await c.close();
  }
  {
    /* marks that were stored before the kit kept the text of a promise by itself */
    console.log('marks of an older page');
    const c = await b.newContext(); let v = 1; await c.addInitScript(FAKE); const p = await c.newPage(), errs = []; p.on('pageerror', e => errs.push(e.message));
    await c.route('**/*', r => r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(process.argv[1 + v], 'preview.html'), 'utf8') }) : r.abort());
    const open = async () => { await p.goto('http://x.test/'); await p.waitForTimeout(300); }; await open();
    await p.evaluate(() => {
      const d = JSON.parse(localStorage.getItem('fakedb')); Object.values(d.opened).forEach(x => { const o = JSON.parse(x.of); Object.values(o).forEach(e => { delete e.s; e.t = 'Promise P-2'; }); x.of = JSON.stringify(o); });
      Object.keys(localStorage).filter(k => k !== 'fakedb').forEach(k => localStorage.removeItem(k)); localStorage.setItem('fakedb', JSON.stringify(d));
    });
    v = 2; await open();
    const told = id => p.evaluate(i => { const e = document.querySelector(`[data-point="${i}"]`), l = [...e.querySelectorAll('.bf-told')]; for (let n = e.nextElementSibling; n && n.hasAttribute('data-bf'); n = n.nextElementSibling) if (n.matches('.bf-told')) l.push(n); return l.map(x => x.textContent); }, id);
    const one = await told('reminders'), two = await told('ties');
    ok('what nobody kept is not promised under Exact words', one.join() === 'The exact words changed too, and what they said before was not kept.', one);
    ok('where a part of it is known, that part stands there', two.join() === 'The sentence is the same. What changed stands under Exact words.', two);
    await p.locator('[data-point="ties"] .bf-acts .bf-open').click();
    ok('and it does', (await p.locator('[data-point="ties"] .bf-words:visible .bf-bit').innerText()).includes('Who may open it?'), 0);
    ok('no errors there', !errs.length, errs); await c.close();
  }
  await b.close(); console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
