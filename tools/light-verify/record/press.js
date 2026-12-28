// Presses Approve and Reject in an article as a reader would. A stand-in takes the place of the page's comments. Nothing leaves this machine.
// Usage: node record/press.js FOLDER DRAFT_FOLDER SCRATCH_DIR
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const [folder, draft, scratch] = process.argv.slice(2);

/* What the page finds as window.claude. `mode` is what sending does: ok, refuse, unsure or none. */
const FAKE = (mode) => {
  window.posted = [];
  window.sending = mode;
  const comments = {
    canSendToClaude: async () => 'available',
    anchorFor: async (e) => e.tagName,
    sendToClaude: async ({ text }) => {
      if (window.sending === 'refuse') throw { code: 'rate_limited' };
      if (window.sending === 'unsure') throw { code: 'internal' };
      window.posted.push(text);
      return { threadId: 't1' };
    },
  };
  window.claude = { use: async (n) => (n === 'comments' && mode !== 'none' ? comments : null) };
};

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};
const manifest = JSON.parse(fs.readFileSync(path.join(folder, 'manifest.json'), 'utf8'));

async function open(b, from, mode, view) {
  const c = await b.newContext({ viewport: { width: 1280, height: 900 }, ...view });
  const errs = [];
  await c.route('**/*', (r) => (r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(from, 'preview.html'), 'utf8') }) : r.abort()));
  await c.addInitScript(FAKE, mode);
  const p = await c.newPage();
  p.setDefaultTimeout(3000);
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('http://x.test/');
  await p.waitForTimeout(150);
  const press = async (name) => { await p.locator('.bf-gate').getByRole('button', { name, exact: true }).click(); };
  return { c, p, errs, press, posted: () => p.evaluate(() => window.posted), said: () => p.locator('.bf-gate .bf-said').textContent() };
}

(async () => {
  const b = await chromium.launch();
  try {
    let t = await open(b, folder, 'ok');
    ok('no error of a script', !t.errs.length, t.errs);
    ok('nothing is sent by opening the page', !(await t.posted()).length);
    await t.press('Approve');
    const covers = await t.p.locator('.bf-gate').innerText();
    ok('the first press says what the yes covers and sends nothing', covers.includes('design gate plan of shop, round 1') && covers.includes('1 promise') && covers.includes('1 question') && !(await t.posted()).length, covers);
    await t.p.waitForTimeout(550);
    await t.press('Send the approval');
    await t.p.waitForTimeout(100);
    const yes = await t.posted();
    ok('the second press sends one sentence with round, page and content', yes.length === 1 && new RegExp(`^I approve the design gate plan of shop, round 1, page ${manifest.press}, content [0-9a-f]{8}\\.$`).test(yes[0]), yes);
    ok('and says so', (await t.said()).startsWith('Sent.'), await t.said());
    await t.p.reload();
    await t.p.waitForTimeout(150);
    ok('the page remembers it', (await t.said()).includes('approval'), await t.said());
    await t.c.close();

    t = await open(b, folder, 'ok');
    await t.p.locator('.bf-gate').getByRole('button', { name: 'Approve', exact: true }).dblclick();
    await t.p.waitForTimeout(100);
    ok('a double click sends nothing', !(await t.posted()).length, await t.posted());
    await t.press('Back');
    await t.p.locator('.bf-answer label', { hasText: 'ten minutes' }).click();
    await t.press('Approve');
    ok('a picked answer that is not sent holds the yes back', (await t.said()).includes('Press Done first') && !(await t.p.getByRole('button', { name: 'Send the approval' }).isVisible()), await t.said());
    await t.p.locator('.bf-done', { hasText: 'Done' }).first().click();
    await t.p.waitForTimeout(150);
    await t.press('Approve');
    await t.p.waitForTimeout(550);
    await t.press('Send the approval');
    await t.p.waitForTimeout(100);
    const two = await t.posted();
    ok('the answers go first and the yes alone after them', two.length === 2 && two[0].startsWith('Questions answered.') && two[1].startsWith('I approve'), two);
    await t.c.close();

    t = await open(b, folder, 'ok');
    await t.press('Reject');
    await t.p.locator('.bf-gate textarea').first().fill('Keep it for\nan hour.');
    await t.p.waitForTimeout(550);
    await t.press('Send the rejection');
    await t.p.waitForTimeout(100);
    const no = await t.posted();
    ok('a no takes its note along', no.length === 1 && /^I reject the .*\.\nNote: Keep it for\nan hour\.$/.test(no[0]), no);
    await t.c.close();

    for (const [mode, says] of [['refuse', 'was not sent'], ['unsure', 'not certain'], ['none', 'was not sent']]) {
      t = await open(b, folder, mode);
      await t.press('Approve');
      await t.p.waitForTimeout(550);
      await t.press('Send the approval');
      await t.p.waitForTimeout(200);
      const hand = await t.p.locator('.bf-gate textarea').last().inputValue();
      ok(`sending ${mode}: it says so and gives the sentence to copy`, (await t.said()).includes(says) && hand.startsWith('I approve the'), [await t.said(), hand]);
      await t.c.close();
    }

    t = await open(b, folder, 'ok');
    await t.p.locator('summary', { hasText: 'What a reader found' }).click();
    const report = await t.p.locator('.bf-report').innerText();
    ok('the report stands there as plain text', report.includes('<img src=x') && report.includes('Not looked at') && !(await t.p.evaluate(() => window.pwned)), report);
    await t.c.close();

    t = await open(b, draft, 'ok');
    const drafted = await t.p.locator('[data-kit="gate"]').innerText();
    ok('a draft has no buttons and holds no sentence', drafted.includes('This is a draft') && !(await t.p.locator('.bf-gate').count()) && !(await t.p.content()).includes('I approve the'), drafted);
    await t.c.close();

    for (const [name, view] of [['phone-dark', { viewport: { width: 360, height: 740 }, colorScheme: 'dark' }], ['wide-light', {}]]) {
      t = await open(b, folder, 'ok', view);
      await t.press('Reject');
      const wide = await t.p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      const low = await t.p.locator('.bf-gate button:visible').evaluateAll((l) => l.filter((x) => x.getBoundingClientRect().height < 24).length);
      ok(`${name}: nothing scrolls sideways and the buttons can be hit`, wide <= 0 && !low, [wide, low]);
      await t.p.locator('.bf-gate').screenshot({ path: path.join(scratch, `press-${name}.png`) });
      await t.c.close();
    }
  } finally {
    await b.close();
  }
  console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})().catch((e) => { console.log(`  FAIL  the check did not run to its end: ${e.message}`); console.log(`PASS ${all - bad} / FAIL ${bad + 1} / NOT BUILT 0`); process.exit(1); });
