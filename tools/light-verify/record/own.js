// Opens the engine's own pages of a design gate and of a final gate as a reader in Tokyo would.
// Usage: node record/own.js DESIGN_HTML FINAL_HTML FINDING SCRATCH_DIR     (needs Playwright)
const { chromium } = require('playwright');
const path = require('path');
let pass = 0;
let fail = 0;
function check(what, good, seen) {
  if (good) pass += 1;
  else fail += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
}
const ISO = /\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ/;
(async () => {
  const [design, final, finding, scratch] = process.argv.slice(2);
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 1100, height: 900 }, timezoneId: 'Asia/Tokyo' });
  const errors = [];
  const open = async (file) => {
    const tab = await context.newPage();
    tab.on('pageerror', (e) => errors.push(e.message));
    await tab.goto(`file://${path.resolve(file)}`);
    await tab.waitForTimeout(400);
    return tab;
  };
  // What stands in the open, and then with every fold opened.
  const shown = (tab) => tab.evaluate(() => document.querySelector('#app').innerText);
  const unfold = async (tab) => {
    await tab.evaluate(() => document.querySelectorAll('#app details').forEach((d) => { d.open = true; }));
    await tab.waitForTimeout(200);
    return shown(tab);
  };
  let tab = await open(design);
  let text = await shown(tab);
  check('the decision stands on the page of the design', text.includes('The table is one file'), text.slice(0, 300));
  check('who made it does not stand in the open', !/builder-7|\bWho\b/i.test(text.replace(/who and where it comes from/gi, '')), text.match(/.*builder-7.*/));
  check('it stands in a fold', /builder-7/.test(await unfold(tab)));
  check('with nothing to know before the answer there is no heading for it', !/before you answer/i.test(text));

  tab = await open(final);
  text = await shown(tab);
  await tab.screenshot({ path: path.join(scratch, 'final.png') });
  const top = (await tab.locator('#dp-intro').innerText()).split('\n').filter(Boolean);
  check('the cautions of a final gate have a heading of their own', /^before you answer$/i.test(top[1] || ''), top);
  check('a clean look beside a finding that was set aside does not say that nothing was left open', /nothing was left open but what was set aside/.test(text) && !/nothing was left open\./.test(text), top);
  check('the finding that was set aside is told by what was found', text.includes(`A long input stops the program (${finding}, set aside by the main session`), top);
  check('who verified does not stand in the open', !/Verified by/.test(text), text.match(/.*Verified by.*/));
  const now = new Date().toLocaleDateString('en-GB', { timeZone: 'Asia/Tokyo', day: 'numeric', month: 'long', year: 'numeric' });
  check('a time is shown by the clock of the reader', !ISO.test(text) && text.includes(now) && /GMT\+9|JST/.test(text), top);
  check('and the exact one is in its title', ISO.test((await tab.locator('#dp-intro time').first().getAttribute('title')) || ''));
  const all = await unfold(tab);
  check('the same in the folds', !ISO.test(all) && /first met the engine/.test(all) && /Verified by/.test(all), all.match(new RegExp(`.*${ISO.source}.*`)));
  check('the pages throw no error', errors.length === 0, errors);
  await browser.close();
  console.log(`PASS ${pass} / FAIL ${fail} / NOT BUILT 0`);
  process.exit(fail ? 1 : 0);
})();
