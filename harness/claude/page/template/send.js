/* Sending from a page to Claude, as comments on the page. A page uses this and nothing else to send. */
const bfSend = (() => {
  const HOLDS = 4096, size8 = s => new TextEncoder().encode(s).length;
  const letters = s => typeof Intl === 'object' && Intl.Segmenter ? [...new Intl.Segmenter().segment(s)].map(x => x.segment) : [...s];
  /* a comment takes no control characters and no half of a character */
  const clean = s => (s.toWellFormed ? s.toWellFormed() : s).replace(/[\u0000-\u0009\u000B-\u001F\u007F-\u009F\u2028\u2029]/g, ' ');
  /* The lines as texts of at most `room` bytes. A line that is longer goes on in the next text, under its number again. */
  function split(lines, room, T) {
    const out = []; let cur = '';
    lines.forEach(({ id, text, picked }) => {
      const add = cur ? cur + '\n' + text : text;
      if (size8(add) <= room) { cur = add; return; }
      if (cur) { out.push(cur); cur = ''; }
      if (size8(text) <= room) { cur = text; return; }
      let left = room, at = 0;
      letters(text).forEach(c => {
        const n = size8(c);
        if (n > left) { out.push(cur); cur = id ? T('sendMore', { id }) + (at >= picked ? T('sendTyped') : '') : ''; left = room - size8(cur); }
        cur += c; left -= n; at += c.length;
      });
    });
    return cur ? out.concat(cur) : out;
  }
  /* a text of the page in one line */
  const flat = s => s.replace(/\s*[\n\v\f\r\u001C-\u001E\u0085\u2028\u2029]\s*/g, ' ');
  /* The answers as messages, each with the first line that the engine knows. A line is {id, text, picked}: `picked` is where the
     words that the reader typed begin. The engine reads each line of a message as an answer of the human, so nothing in one of them, such as an option, its letter or
     a word of the data, begins another. */
  function messages(said, T) {
    const one = s => clean(flat(s)), lines = said.map(({ id, text, picked }) => { const start = one(text.slice(0, picked)); return { id: one(id), text: start + one(text.slice(picked)), picked: start.length }; });
    const head = (i, n) => T('sendHead', { part: n > 1 ? T('sendPart', { i, n }) : '' }) + '\n', parts = split(lines, HOLDS - size8(head(9999, 9999)), T);
    return parts.map((p, i) => head(i + 1, parts.length) + p);
  }
  /* Whether a text has the first line that the engine knows answers by, and nothing a page can set in its place */
  const isAnswers = text => /^Questions answered(?:, part [0-9]+ of [0-9]+)?\. Picks:\n/.test(text);
  /* as much of a text as one comment holds */
  function cut(text, room) {
    let out = '', left = room; for (const c of letters(text)) { left -= size8(c); if (left < 0) break; out += c; } return out;
  }
  /* codes with which it is sure that the comment was not posted; any other failure leaves that open */
  const SURE = ['consent_required', 'forbidden', 'invalid', 'transform_error', 'not_found', 'rate_limited', 'claude_unavailable', 'thread_limit', 'reply_limit', 'not_granted', 'capability_disabled', 'capability_removed'];
  const GONE = ['not_found', 'reply_limit'];
  /* a call that may never answer is given four seconds */
  const soon = p => Promise.race([p, new Promise((_, no) => setTimeout(() => no({ code: 'off', early: true }), 4000))]);
  /* The one thread of this page on the element that `at` gives. */
  function to(at) {
    let api = null, thread = '';
    const reach = Promise.resolve(window.claude && window.claude.use ? window.claude.use('comments') : null).catch(() => null).then(c => { api = c; return c; });
    const can = () => reach.then(c => c ? c.canSendToClaude().catch(() => 'off') : 'off');
    /* {sent: how many arrived, code, sure}: with a `code` the next one did not, and `sure` says whether that is certain */
    async function send(texts) {
      let sent = 0;
      try {
        const c = api || await Promise.race([reach, new Promise(res => setTimeout(res, 4000))]);
        const may = c ? await soon(c.canSendToClaude().catch(() => 'off')) : 'off'; if (may !== 'available') throw { code: may, early: true };
        for (const text of texts) { const got = await c.sendToClaude(thread ? { threadId: thread, text } : { anchor: await soon(c.anchorFor(at())), text }); thread = got.threadId; sent++; }
        return { sent, code: '', sure: true };
      } catch (e) {
        const code = e && e.code || ''; if (GONE.includes(code)) thread = '';
        return { sent, code, sure: !!(e && e.early) || SURE.includes(code) };
      }
    }
    return { can, send };
  }
  return { clean, flat, messages, isAnswers, cut, to, HOLDS, size8 };
})();
