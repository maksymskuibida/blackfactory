/* Sending from a page to Claude, as comments on the page. A page uses this and nothing else to send. */
const bfSend = (() => {
  const HOLDS = 4096, size8 = s => new TextEncoder().encode(s).length;
  const letters = s => typeof Intl === 'object' && Intl.Segmenter ? [...new Intl.Segmenter().segment(s)].map(x => x.segment) : [...s];
  /* a comment takes no control characters and no half of a character */
  const clean = s => (s.toWellFormed ? s.toWellFormed() : s).replace(/[\u0000-\u0009\u000B-\u001F\u007F-\u009F\u2028\u2029]/g, ' ');
  /* The lines as texts of at most `room` bytes. A line that is longer goes on in the next text, behind what `more(line, typed)` gives. */
  function split(lines, room, more) {
    const out = []; let cur = '';
    lines.forEach(l => {
      const { text, picked } = l;
      const add = cur ? cur + '\n' + text : text;
      if (size8(add) <= room) { cur = add; return; }
      if (cur) { out.push(cur); cur = ''; }
      if (size8(text) <= room) { cur = text; return; }
      let left = room, at = 0;
      letters(text).forEach(c => {
        const n = size8(c);
        if (n > left) { out.push(cur); cur = more(l, at >= picked); left = room - size8(cur); }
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
    const head = (i, n) => T('sendHead', { part: n > 1 ? T('sendPart', { i, n }) : '' }) + '\n', parts = split(lines, HOLDS - size8(head(9999, 9999)), ({ id }, typed) => id ? T('sendMore', { id }) + (typed ? T('sendTyped') : '') : '');
    return parts.map((p, i) => head(i + 1, parts.length) + p);
  }
  /* Whether a text has the first line that the engine knows answers by, and nothing a page can set in its place */
  const isAnswers = text => /^Questions answered(?:, part [0-9]+ of [0-9]+)?\. Picks:\n/.test(text);
  /* The no to a gate as messages: the sentence of the button, and below it what the reader typed beside it and their notes, `Note: reminders (A visit is not
     forgotten) | typed: too late`. The engine takes a message for a press only while the first line is that sentence and "Note:" follows it, and a press answers
     its gate and nothing else. So each message is a press of its own, and each note is one line behind that word: no note begins a line. `notes` is a list of
     {id, title, text, old}, and `mark` is "Note:". A title is cut, so that the words of the reader begin in the same message as the name of their point. */
  function noes({ sentence, mark, typed, notes }, T, room = HOLDS) {
    const one = s => clean(flat(s)).trim(), named = s => { const l = letters(one(s).replace(/\|/g, '/')); return l.length > 80 ? l.slice(0, 77).join('') + '...' : l.join(''); }, lines = notes.map(({ id, title, text, old }) => {
      const start = mark + ' ' + named(id) + (title && title !== id ? ' (' + named(title) + ')' : '') + (old ? ', ' + T('pressOld') : '') + ' | ' + T('sendTyped');
      return { text: start + one(text), picked: start.length, more: mark + ' ' + named(id) + ', ' + T('pressMore') + ' | ' + T('sendTyped') };
    });
    if (typed) lines.unshift({ text: mark + ' ' + typed, picked: mark.length + 1, more: mark + ' ' + T('pressMore') + ' | ' + T('sendTyped') });
    const part = (i, n) => mark + ' ' + T('pressPartOf', { i, n }) + '\n', head = sentence + '\n';
    const parts = split(lines, room - size8(head + part(9999, 9999)), l => l.more);
    return parts.length ? parts.map((p, i) => head + (parts.length > 1 ? part(i + 1, parts.length) : '') + p) : [sentence];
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
  return { clean, messages, noes, isAnswers, to, flat };
})();
