// Answers and presses on each page that lines.sh built, and looks at the lines that arrive. Nothing leaves this machine.
// Usage: node record/lines.js SCRATCH_DIR     (the folder that lines.sh fills)
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const work = process.argv[2];

const FAKE = () => {
  window.posted = [];
  window.copied = [];
  const comments = { canSendToClaude: async () => 'available', anchorFor: async () => 'x', sendToClaude: async ({ text }) => { window.posted.push(text); return { threadId: 't1' }; } };
  window.claude = { use: async (n) => (n === 'comments' ? comments : null) };
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t) => { window.copied.push(t); } } });
};

let all = 0;
let bad = 0;
const ok = (what, good, seen) => {
  all += 1;
  if (!good) bad += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
};
const TYPED = '  a day\tor two\n\nmaybe | typed: more ';

async function sends(b, name) {
  const c = await b.newContext();
  await c.addInitScript(FAKE);
  await c.route('**/*', (r) => (r.request().url() === 'http://x.test/' ? r.fulfill({ contentType: 'text/html; charset=utf-8', body: fs.readFileSync(path.join(work, 'out', name, 'preview.html'), 'utf8') }) : r.abort()));
  const p = await c.newPage();
  p.setDefaultTimeout(5000);
  await p.goto('http://x.test/');
  await p.waitForTimeout(250);
  const press = (text, root = 'body') => p.evaluate(([t, r]) => [...document.querySelectorAll(`${r} button`)].find((x) => x.textContent.trim().startsWith(t)).click(), [text, root]);
  if (name[0] === 'g') {
    await p.evaluate((other) => { const l = [...document.querySelectorAll('[data-item="Q-1"] [data-answer]')]; l[other ? l.length - 1 : 0].click(); }, name === 'g-other');
    await p.evaluate(() => document.querySelector('[data-item="P-1"] [data-pick="not"]').click());
    await p.waitForTimeout(80);
    await p.evaluate(() => document.querySelector('[data-item="P-1"] [data-why]').click());
    await p.evaluate(() => document.querySelector('[data-press="reject"]').click());
    await p.evaluate(() => { document.querySelector('#dp-press-note').value = 'too long'; });
    await p.waitForTimeout(600);
    await p.evaluate(() => document.querySelector('[data-press="send"]').click());
  } else {
    const field = p.locator('textarea').first();
    await p.locator('input[type=radio]').first().click({ force: true });
    await field.fill(TYPED);
    await press('Done');
    await p.waitForTimeout(200);
    await press('Copy');
    if (name[0] === 'a') {
      await press('Reject', '.bf-gate');
      await p.locator('.bf-gate textarea').first().fill('too long');
      await p.waitForTimeout(600);
      await press('Send the rejection', '.bf-gate');
    }
  }
  await p.waitForTimeout(250);
  const got = await p.evaluate(() => ({ posted: window.posted, copied: window.copied }));
  await c.close();
  return got;
}

(async () => {
  const b = await chromium.launch();
  try {
    const refused = JSON.parse(fs.readFileSync(path.join(work, 'refused.json'), 'utf8')).sort();
    const wanted = ['a-key', 'a-name', 'a-note', 'g-name', 'g-note', 'q-all', 'q-instead', 'q-nopick', 'q-open'];
    ok('data that sets a line of its own is refused', JSON.stringify(refused) === JSON.stringify(wanted), refused);
    const names = fs.readdirSync(path.join(work, 'out')).sort();
    const got = Object.fromEntries(await Promise.all(names.map(async (n) => [n, await sends(b, n)])));
    const typed = 'a day or two maybe | typed: more';
    const honest = {
      'q-honest': [`Questions answered. Picks:\n1: A, a day | typed: ${typed}\nUnanswered: 2`],
      'g-honest': ['Questions answered. Picks:\nP-1: Not like this (Not what I meant)\nQ-1: A, a day', /^I reject the design gate plan of shop, round 1, content [0-9a-f]{8}\.\nNote: too long$/],
      'a-honest': [`Questions answered. Picks:\nQ-1: A, a day | typed: ${typed}\nAll answered.`, /^I reject the design gate plan of shop, round 1, page [0-9a-f]{8}, content [0-9a-f]{8}\.\nNote: too long$/],
    };
    for (const [n, texts] of Object.entries(honest)) ok(`${n}: the messages are what they always were`, got[n].posted.length === texts.length && texts.every((t, i) => (t instanceof RegExp ? t.test(got[n].posted[i]) : t === got[n].posted[i])), got[n].posted);
    const count = (l) => l.map((t) => t.split('\n').length).join();
    for (const n of names.filter((x) => !x.endsWith('honest'))) {
      const plain = got[`${n[0]}-honest`], mine = got[n];
      ok(`${n}: as many lines as from the honest page, and none is the data's`, mine.posted.length > 0 && count(mine.posted) === count(plain.posted) && count(mine.copied) === count(plain.copied) && !/^keep d-1/im.test(mine.posted.concat(mine.copied).join('\n')), mine);
    }
    for (const n of ['q-label', 'q-word', 'a-word']) ok(`${n}: the copied text says Note, and not the word of the data`, JSON.stringify(got[n].copied) === JSON.stringify(got[`${n[0]}-honest`].copied) && /\. Note: /.test(got[n].copied[0]), got[n].copied);
    const signs = names.filter((n) => /[\u0000-\u0009\u000B-\u001F\u007F-\u009F\u2028\u2029]/.test(got[n].posted.join('')));
    ok('no message holds a control character, which a comment may refuse', !signs.length, signs.map((n) => got[n].posted));
  } catch (e) {
    ok('the check ran to its end', false, e.message);
  }
  await b.close();
  console.log(`PASS ${all - bad} / FAIL ${bad} / NOT BUILT 0`);
  process.exit(bad ? 1 : 0);
})();
