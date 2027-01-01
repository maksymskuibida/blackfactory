// Reads an article and a gate page as a person would, and looks at what leaves the page, what stays and how it comes back. Nothing leaves this machine.
// Usage: node record/unread.js SCRATCH_DIR     (the folder that unread.sh fills)
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const work = process.argv[2];

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};

async function open(b, name, view) {
  const c = await b.newContext({ viewport: { width: 1280, height: 900 }, ...view });
  const errs = [];
  await c.route('**/*', (r) => (r.request().url().startsWith('http://x.test/') ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, 'out', name, 'preview.html'), 'utf8') }) : r.abort()));
  const p = await c.newPage();
  p.setDefaultTimeout(3000);
  p.on('pageerror', (e) => errs.push(e.message));
  const go = async (hash = '') => { await p.goto('about:blank'); await p.goto(`http://x.test/${hash}`); await p.waitForTimeout(200); };
  await go();
  /* seen: on the screen as it stands, without a press or a move of the page */
  const seen = (text) => p.evaluate((t) => [...document.querySelectorAll('button, span')].some((e) => { const r = e.getBoundingClientRect(); return e.textContent.trim().startsWith(t) && r.width > 0 && r.top >= 0 && r.bottom <= innerHeight + 1 && r.left >= -1 && r.right <= innerWidth + 1; }), text);
  const shot = (n) => p.screenshot({ path: path.join(work, `${n}.png`) });
  const wide = () => p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  return { c, p, errs, go, seen, shot, wide };
}

async function article(b, name, view, size) {
  console.log(`an article ${name === 'bar' ? 'with the bar' : 'without a bar'}, ${size}`);
  const t = await open(b, name, view), { p } = t;
  const at = (id) => p.locator(`[data-point="${id}"]`), vis = (id) => at(id).isVisible();
  const read = async (id) => { await (await at(id).locator('.bf-acts').count() ? at(id).locator('.bf-acts') : p.locator(`[data-point="${id}"] + .bf-acts`)).getByRole('button', { name: 'Read', exact: true }).click(); await p.waitForTimeout(60); };
  const ids = ['keep', 'desk', 'rule', 'kept', 'covers', 'only', 'only2', 'only3'];
  ok('on the first visit everything is there', (await Promise.all(ids.map(vis))).every(Boolean) && !(await t.seen('Show all')) && !(await p.locator('.bf-allread').isVisible()), '');
  await read('desk');
  ok('a point that was read leaves at once', !(await vis('desk')) && await vis('keep'), '');
  ok('how many are hidden, Show all and the way to take it back are on the screen', await t.seen('1 point is hidden') && await t.seen('Show all') && await t.seen('Undo: The desk'), await p.locator('.bf-sight, .bf-strip').innerText());
  await t.shot(`${name}-${size}-one`);
  await p.locator('[data-kit="undo"] button').click();
  await p.waitForTimeout(700);
  ok('one press takes it back', await vis('desk') && (await p.evaluate(() => bfKit.state('desk'))) === 'unread' && !(await t.seen('Show all')), '');
  await read('desk');
  await at('keep').getByRole('button', { name: 'Note', exact: true }).click();
  await at('keep').locator('textarea').fill('Why not ten?');
  await p.waitForTimeout(750);
  await read('keep');
  ok('one with an unfinished note stays', await vis('keep'), '');
  await read('rule');
  ok('one with an entry that waits for an answer stays', await vis('rule'), '');
  await read('kept');
  ok('one with an entry that a yes closes goes', !(await vis('kept')), '');
  for (const id of ['only', 'only2', 'only3']) await read(id);
  ok('a part stays, and says in a line what it hides, also when only its heading is left', !(await vis('only')) && !(await vis('only2')) && !(await vis('only3')) && await p.locator('#loose [data-entry="RP-1"]').isVisible() && await p.locator('#words div p').isVisible() && (await p.locator('#bare').innerText()).replace(/\s+/g, ' ') === 'Nothing beside it 1 point here is read. Show', await p.locator('#bare').innerText());
  await p.locator('#bare .bf-gap button').click();
  ok('Show shows them there and nowhere else, and Hide hides them', await vis('only3') && !(await vis('only')) && (await p.locator('#bare .bf-gap button').innerText()) === 'Hide', '');
  await p.locator('#bare .bf-gap button').click();
  ok('and the keyboard stays on it', !(await vis('only3')) && await p.evaluate(() => document.activeElement.textContent === 'Show'), '');
  await read('covers');
  ok('what a yes covers and the buttons stay', await vis('covers') && await p.locator('.bf-gate').isVisible() && await p.locator('.bf-all').isVisible(), '');
  ok('all is read, so the page says so and what stays', (await p.locator('.bf-allread').innerText()).includes('Nothing on this page is left to read.') && (await p.locator('.bf-allread').innerText()).includes('2 points stay'), await p.locator('.bf-allread').innerText());
  await at('keep').getByRole('button', { name: 'Finish the note' }).click();
  ok('the note is finished, so its point goes, and its part says so', !(await vis('keep')) && await t.seen('2 points here are read.'), '');
  await p.evaluate(() => scrollTo(0, 0));
  await t.shot(`${name}-${size}-all`);
  await p.locator('.bf-allread').getByRole('button').click();
  await p.waitForTimeout(700);
  ok('and leads to the buttons', await t.seen('Approve') && await t.seen('Reject'), '');
  ok('6 are hidden, wherever the page stands', await t.seen('6 points are hidden') && await t.seen('Show all'), await p.locator('.bf-sight, .bf-strip').innerText());
  await t.go();
  ok('a later visit opens with what is unread', !(await vis('desk')) && await vis('rule') && await t.seen('6 points are hidden'), '');
  await p.locator('a[href="#desk"]').last().click();
  await p.waitForTimeout(700);
  ok('a link to a hidden point opens it', await vis('desk') && !(await vis('keep')), '');
  await t.go('#keep');
  ok('so does the address of the page', await vis('keep') && !(await vis('desk')), '');
  if (name === 'bar') {
    if (size === 'phone') await p.getByRole('button', { name: 'More', exact: true }).click();
    await p.locator('.bf-parts summary').click();
    await p.locator('.bf-partlist a').first().click();
    await p.waitForTimeout(700);
    ok('and the list of parts', await vis('desk') && await vis('keep'), '');
  }
  await p.locator('[data-kit="hidden"] button').focus();
  await p.keyboard.press('Enter');
  ok('one press shows all, and the keyboard stays there', (await Promise.all(ids.map(vis))).every(Boolean) && (await p.evaluate(() => document.activeElement.textContent)) === 'Hide what is seen', await p.evaluate(() => document.activeElement.textContent));
  await t.go();
  ok('the choice is kept for the next visit', (await Promise.all(ids.map(vis))).every(Boolean) && await t.seen('Hide what is seen'), '');
  await p.locator('[data-kit="hidden"] button').click();
  await t.go();
  ok('and the other one too', !(await vis('desk')), '');
  await p.evaluate(() => scrollTo(0, document.body.scrollHeight));
  await p.waitForTimeout(100);
  const under = await p.evaluate(() => { const s = document.querySelector('.bf-strip'), g = [...document.querySelectorAll('main *')].filter((e) => e.offsetParent).map((e) => e.getBoundingClientRect().bottom); return s ? Math.max(...g) - s.getBoundingClientRect().top : 0; });
  ok('nothing at the end is covered, and nothing scrolls sideways', under <= 0 && (await t.wide()) <= 0, [under, await t.wide()]);
  ok('no error of a script', !t.errs.length, t.errs);
  await t.c.close();
}

async function others(b) {
  console.log('an article that turns the default off');
  let t = await open(b, 'off');
  const read = (id) => t.p.locator(`[data-point="${id}"] .bf-acts`).getByRole('button', { name: 'Read', exact: true }).click();
  await read('desk');
  ok('a read point stays', await t.p.locator('[data-point="desk"]').isVisible() && !(await t.seen('Show all')), '');
  await t.p.getByRole('button', { name: 'Unread only', exact: true }).click();
  ok('until the reader turns it on', !(await t.p.locator('[data-point="desk"]').isVisible()), '');
  await t.go();
  ok('and that is kept', !(await t.p.locator('[data-point="desk"]').isVisible()), '');
  await t.c.close();

  console.log('an article that asks');
  t = await open(b, 'asks');
  for (const id of ['ask', 'shown', 'told']) await read(id);
  const vis = (id) => t.p.locator(`[data-point="${id}"]`).isVisible();
  ok('a point with an open question stays, also one that only shows it, and Done too', await vis('ask') && await vis('shown') && !(await vis('told')) && await t.p.getByRole('button', { name: 'Done', exact: true }).isVisible(), [await vis('ask'), await vis('shown'), await vis('told')]);
  await t.p.locator('.bf-answer label', { hasText: 'ten minutes' }).click();
  ok('so does one whose answer is picked and not sent', await vis('ask'), '');
  ok('no error of a script there', !t.errs.length, t.errs);
  await t.c.close();
}

async function own(b, view, size) {
  console.log(`the page of the gate, ${size}`);
  const t = await open(b, 'own-gate', view), { p } = t;
  const row = (id) => p.locator(`[data-item="${id}"]`), vis = (id) => row(id).isVisible(), ids = ['D-4', 'RP-1', 'P-1', 'Q-1', 'N-1', 'N-2'];
  const read = async (id) => { await row(id).locator('[data-read]').click(); await p.waitForTimeout(60); };
  ok('on the first visit everything is there', (await Promise.all(ids.map(vis))).every(Boolean) && !(await p.locator('#dp-allread').isVisible()), '');
  ok('it takes no answer, and the one it has stands there', !(await p.locator('[data-answer]').count()) && (await row('Q-1').innerText()).includes('five minutes') && !(await row('Q-1').innerText()).includes('still open'), await row('Q-1').innerText());
  await read('N-1');
  ok('a read item leaves at once, with the way to take it back', !(await vis('N-1')) && await t.seen('1 hidden') && await t.seen('Show') && await t.seen('Mark unread'), [await t.seen('1 hidden'), await t.seen('Show'), await t.seen('Mark unread')]);
  await t.shot(`own-${size}-one`);
  await p.locator('#toast button').click();
  ok('one press takes it back', await vis('N-1'), '');
  for (const id of ids) await read(id);
  ok('what waits for an answer stays, and all else goes', await vis('RP-1') && !(await Promise.all(ids.filter((i) => i !== 'RP-1').map(vis))).some(Boolean), '');
  ok('the page says that all is read, and the buttons stay', (await p.locator('#dp-allread').innerText()).includes('You have read everything') && (await p.locator('#dp-allread').innerText()).includes('1 item stays') && await p.locator('[data-press="approve"]').isVisible() && await p.locator('[data-press="reject"]').isVisible(), await p.locator('#dp-allread').innerText());
  await p.evaluate(() => scrollTo(0, 0));
  await t.shot(`own-${size}-all`);
  await t.go('#i-N-1');
  ok('the address of a hidden item opens it', await vis('N-1') && !(await vis('N-2')), '');
  await t.go();
  await p.locator('#dp-nav a').last().click();
  await p.waitForTimeout(100);
  ok('the way to a section with nothing left in sight opens it', await vis('N-1') && await vis('N-2') && !(await vis('P-1')), '');
  await p.locator('#bar-show').click();
  ok('one press shows all', (await Promise.all(ids.map(vis))).every(Boolean), '');
  await t.go();
  ok('and that is kept for the next visit', (await Promise.all(ids.map(vis))).every(Boolean), '');
  ok('nothing scrolls sideways, and no script failed', (await t.wide()) <= 0 && !t.errs.length, [await t.wide(), t.errs]);
  await t.c.close();
}

async function moved(b) {
  console.log('a contradiction whose proposal a yes takes');
  let t = await open(b, 'moved');
  const text = await t.p.locator('[data-point="pair"]').innerText();
  ok('it stands with its proposal and waits for nobody', text.includes('Proposed: D-2 holds.') && text.includes('A yes takes what is proposed') && !text.includes('Waits') && (await t.p.locator('[data-kit="next"]').innerText()) === 'No open question', text);
  for (const id of ['near', 'near2']) await t.p.locator(`[data-point="${id}"] + .bf-acts`).getByRole('button', { name: 'Read', exact: true }).click();
  ok('it stays when the point beside it is read, and its part too', await t.p.locator('#beside [data-question]').isVisible() && !(await t.p.locator('[data-point="near"]').isVisible()) && (await t.p.locator('#settled').innerText()).includes('1 point here is read.'), '');
  await t.c.close();
  t = await open(b, 'own-moved');
  ok('on the page of the gate too', !(await t.p.locator('[data-item="W-1"]').innerText()).includes('still open') && !fs.readFileSync(path.join(work, 'said-moved.txt'), 'utf8').includes('open question'), '');
  await t.c.close();
}

async function stillOpen(b) {
  const t = await open(b, 'own-open'), row = t.p.locator('[data-item="Q-1"]');
  const text = await row.innerText();
  ok('an open question stands there with its options, no control, and what happens with it', text.includes('ten minutes') && text.includes('This question is still open') && !(await row.locator('[data-answer]').count()), text);
  await row.locator('[data-read]').click();
  ok('and it stays when it is read', await row.isVisible(), '');
  await t.p.locator('[data-press="approve"]').click();
  ok('a yes says that it has no answer', (await t.p.locator('#dp-press-says').innerText()).includes('1 question on this page has no answer yet'), await t.p.locator('#dp-press-says').innerText());
  await row.scrollIntoViewIfNeeded();
  await t.shot('own-open');
  await t.c.close();
  const said = fs.readFileSync(path.join(work, 'said-open.txt'), 'utf8');
  ok('the build names it and says what to do', /holds no open question.*Q-1 "How long/.test(said) && said.includes('open the gate again') && !fs.readFileSync(path.join(work, 'said-gate.txt'), 'utf8').includes('open question'), said);
}

(async () => {
  const b = await chromium.launch(), phone = { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true };
  try {
    for (const [size, view] of [['phone', phone], ['wide', {}]]) {
      await article(b, 'bar', view, size);
      await article(b, 'plain', view, size);
      await own(b, view, size);
    }
    await others(b);
    await stillOpen(b);
    await moved(b);
  } catch (e) {
    ok('the check ran to its end', false, e.message);
  }
  await b.close();
  console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
