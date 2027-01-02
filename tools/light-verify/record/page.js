// Opens a built gate page in a browser and uses it as a reader would: read mark, judgement, note, reload.
// Usage: node record/page.js PREVIEW_HTML SCRATCH_DIR     (needs Playwright)
const { chromium } = require('playwright');
const path = require('path');
let pass = 0;
let fail = 0;
function check(what, good, seen) {
  if (good) pass += 1;
  else fail += 1;
  console.log(`  ${good ? 'ok   ' : 'FAIL '} ${what}${good ? '' : ` (seen: ${JSON.stringify(seen)})`}`);
}
(async () => {
  const [page, scratch] = [process.argv[2], process.argv[3]];
  const browser = await chromium.launchPersistentContext(path.join(scratch, 'browser'), { viewport: { width: 1100, height: 900 } });
  const tab = await browser.newPage();
  const errors = [];
  tab.on('pageerror', (e) => errors.push(e.message));
  await tab.goto(`file://${path.resolve(page)}`);
  await tab.waitForTimeout(500);
  const read = () => tab.evaluate(() => (document.body.innerText.match(/(\d+) of \d+ read/) || [])[1]);
  const text = await tab.evaluate(() => document.body.innerText);
  check('nothing is read at first', (await read()) === '0', await read());
  const count = async (name) => tab.getByRole('button', { name, exact: true }).count();
  const items = await count('Read');
  check('every item can be judged and noted', items > 0 && (await count('Like this')) === items && (await count('Not like this')) === items && (await count('Note')) === items, items);
  check('code is on the page', /return v \* TABLE/.test(text), text.length);
  check('options stand side by side', /refuse it/.test(text) && /guess the nearest/.test(text), text.length);
  // textContent, because a section that was folded is no part of innerText.
  check('a section that holds nothing counts no items', !/\b0 items\b/.test(await tab.evaluate(() => document.querySelector('main, body').textContent)));
  const pictures = await tab.$$eval('img', (all) => all.map((i) => i.naturalWidth));
  check('a picture is shown', pictures.length > 0 && pictures.every((w) => w > 0), pictures);
  await tab.getByRole('button', { name: 'Read', exact: true }).first().click();
  await tab.waitForTimeout(300);
  check('a read mark counts', (await read()) === '1', await read());
  await tab.reload();
  await tab.waitForTimeout(500);
  check('the mark is there after a reload', (await read()) === '1', await read());
  await tab.screenshot({ path: path.join(scratch, 'page.png') });
  check('the page throws no error', errors.length === 0, errors);
  await browser.close();
  console.log(`PASS ${pass} / FAIL ${fail} / NOT BUILT 0`);
  process.exit(fail ? 1 : 0);
})();
