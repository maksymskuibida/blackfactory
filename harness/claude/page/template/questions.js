/* A question page: groups of questions, one answer each, and Done, which sends them to Claude. Every word comes from "strings".
   Each answer is stored in the page's database as it is made, so that Claude can read it at any time, and beside that in this browser.
   A published page needs the capabilities "db" and "comments". Without the first, answers stay in this browser; without the second,
   or when sending fails, they can be copied. */
{
  const D = JSON.parse(document.getElementById('dp-data').textContent), S = D.strings, KEY = 'bf-questions-' + D.key, OTHER = 'other';
  const $ = id => document.getElementById(id), LETTER = i => String.fromCharCode(65 + i);
  const T = (k, v) => Object.keys(v || {}).reduce((s, n) => s.split('{' + n + '}').join(String(v[n])), S[k] || '');
  const plain = s => String(s).replace(/`/g, '');
  /* el('p', 'class', child, 'text', ...): text goes in as text, never as HTML */
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids.filter(k => k)); return e; };
  /* text between backticks is shown as code */
  const rich = s => { const p = String(s).split('`'); if (p.length % 2 === 0) { const t = p.pop(); p[p.length - 1] += '`' + t; } return p.map((x, i) => i % 2 ? el('code', '', x) : x); };
  const paras = s => String(s).split('\n').filter(x => x.trim()).map(x => el('p', '', ...rich(x.trim())));
  const lbl = k => el('span', 'd-lbl', T(k));
  const Q = [], G = [];

  /* ---------------------------------------------------------------- the answers, and the copy in this browser
     R holds one record for each question, by its number: {question, letter, option, other, text, answered, at, asked, options, was}.
     `option` is the text of the pick and `text` what the reader typed. `asked` and `options` say what the answer was given to. The
     same record is a document of the collection "picks" in the page's database. What comes from there or from the browser is data
     from outside: only the known fields of the known kinds are taken. */
  const str = x => typeof x === 'string' ? x : '', time = x => { const d = new Date(typeof x === 'string' || typeof x === 'number' ? x : NaN); return isNaN(d) ? '' : d.toISOString(); };
  const record = d => d && typeof d === 'object' && time(d.at) ? Object.assign({ question: str(d.question), letter: str(d.letter), option: str(d.option), other: d.other === true, text: str(d.text), answered: d.answered === true,
    at: time(d.at), asked: str(d.asked), options: Array.isArray(d.options) ? d.options.filter(x => typeof x === 'string') : [] }, d.was && typeof d.was === 'object' ? { was: { asked: str(d.was.asked), answer: str(d.was.answer) } } : {}) : null;
  const read = () => { try { const v = JSON.parse(localStorage.getItem(KEY) || '{}'); return v && typeof v === 'object' ? v : {}; } catch (e) { return {}; } };
  const R = {}, setOf = l => JSON.stringify([...(l || [])].sort()), offered = q => (q.options || []).map(o => o.text);
  let kept = true; try { localStorage.setItem(KEY + '-try', '1'); localStorage.removeItem(KEY + '-try'); } catch (e) { kept = false; }
  /* only the question at hand is written, so two open tabs do not undo each other's answers */
  function keep(q) {
    const all = read(); all[q.id] = R[q.id];
    try { localStorage.setItem(KEY, JSON.stringify(all)); } catch (e) { kept = false; }
  }
  /* What the reader changed here since the store last had it: the pick, the text, and the time of the record before that. */
  const own = {};
  function changed(q) {
    const a = answer(q), other = a.pick === OTHER, was = R[q.id], o = own[q.id] = own[q.id] || { base: was ? was.at : '' }, now = Math.max(Date.now(), was ? Date.parse(was.at) + 1 : 0);
    R[q.id] = record({ question: q.id, letter: a.pick && !other ? LETTER(+a.pick) : '', option: other ? T('other') : a.pick ? q.options[+a.pick].text : '', other, text: q.ta.value, answered: a.done, at: now, asked: q.text, options: offered(q), was: q.was });
    if (R[q.id].option !== (was ? was.option : '') || other !== !!(was && was.other)) o.pick = true;
    if (R[q.id].text !== (was ? was.text : '')) o.text = true;
    keep(q); later(q);
  }
  /* An answer counts for the text and the options it was given to. When either changed, the question is open again and what was
     answered stands beside it, also while a new answer is written. The order of the options is no change. */
  function restore(q) {
    const v = R[q.id] || {}, pick = v.other ? '' : v.option || '', typed = v.text || '';
    const same = v.asked === q.text && setOf(v.options) === setOf(offered(q));
    q.was = same || !(pick || v.other || typed.trim()) ? v.was : { asked: v.asked, answer: [pick, pick && typed ? T('noteLabel') + ': ' + typed : typed].filter(Boolean).join('. ') || T('other') };
    q.radios.forEach(r => { r.checked = same && (r.value === OTHER ? v.other : !!pick && q.options[+r.value].text === pick); });
    const v2 = same ? typed : ''; if (q.ta.value !== v2) q.ta.value = v2;
    q.old.textContent = ''; q.old.hidden = !q.was;
    if (q.was) q.old.append(q.note = el('p', '', T('changed')), el('p', '', T('wasAsked') + ': ' + plain(q.was.asked)), el('p', '', T('wasAnswered') + ': ' + plain(q.was.answer)));
  }
  /* A record from elsewhere (d). The newer one wins, except for what the reader changed here and the store does not have yet: the
     pick and the text are held against d each by itself, so neither wipes out the other. While the reader is in a field they typed
     in, d waits until they type on or leave it. */
  const held = {}, sameAsk = (a, b) => a.asked === b.asked && setOf(a.options) === setOf(b.options), after = (...t) => new Date(Math.max(...t.map(Date.parse)) + 1).toISOString();
  function take(q, d) {
    const mine = R[q.id], o = own[q.id];
    if (mine && d.at === mine.at) return;
    if (mine && o) {
      const both = sameAsk(d, mine) && d.at > o.base, pick = both && !o.pick, text = both && !o.text;
      R[q.id] = Object.assign({}, mine, pick ? { letter: d.letter, option: d.option, other: d.other } : {}, text ? { text: d.text } : {}, { at: after(d.at, mine.at) });
    } else if (mine && d.at < mine.at) return;
    else if (q.typing) { held[q.id] = d; return; }
    else R[q.id] = d;
    restore(q); if (R[q.id] !== d) R[q.id].answered = answer(q).done;
    keep(q);
  }
  const letIn = q => { const d = held[q.id]; delete held[q.id]; if (d) take(q, d); };

  /* ---------------------------------------------------------------- the page's database: every answer as it is made
     Nothing is written before the store itself has answered; a copy it kept from an earlier visit does not count. One write at a
     time for a question, and only the newest record. */
  let DB = null, ready = false, asking = true;
  const timer = {}, writing = {}, stored = {}, made = {}, stuck = new Set();
  const waits = q => !!R[q.id] && !held[q.id] && stored[q.id] !== R[q.id].at;
  function write(q) {
    clearTimeout(timer[q.id]); delete timer[q.id];
    const once = () => {
      const v = R[q.id]; (made[q.id] = made[q.id] || new Set()).add(v.at);
      return DB.collection('picks').doc(q.id).set(v).then(() => { stored[q.id] = v.at; stuck.delete(q.id); if (R[q.id].at === v.at) delete own[q.id]; });
    };
    writing[q.id] = (writing[q.id] || Promise.resolve()).then(() => {
      if (!ready || !waits(q)) return null;
      return once().catch(e => { if (['invalid_argument', 'quota_exceeded', 'revoked'].includes(e && e.code)) throw e; return new Promise(res => setTimeout(res, 500 + Math.random() * 1000)).then(() => ready ? once() : null); }).catch(() => { stuck.add(q.id); });
    }).then(tell);
    return writing[q.id];
  }
  function later(q) {
    if (ready) { clearTimeout(timer[q.id]); timer[q.id] = setTimeout(() => write(q), 600); Q.forEach(x => { if (x !== q && stuck.has(x.id)) write(x); }); }
    tell();
  }
  const flush = () => ready ? Promise.all(Q.filter(waits).map(write)) : Promise.resolve();
  function tell() {
    const open = Q.filter(waits).map(q => q.id), lost = open.filter(id => !ready || stuck.has(id));
    const s = !ready && !asking ? T(kept ? 'saveLocal' : 'saveNone') : lost.length ? T('saveNot', { list: lost.join(', ') }) : !ready ? T('saveLoading') : open.length ? T('saving') : T('saved');
    const e = $('qp-saved'); if (e.textContent !== s) { e.textContent = s; e.title = s; }
  }
  /* A listener that ended is set up again: three times soon, and then every half minute, because a lost store can come back. */
  function listen(tries) {
    const fail = e => {
      const soon = (!e || e.code === 'unavailable') && tries < 3; ready = false; if (!soon) asking = false; tell();
      setTimeout(() => listen(soon ? tries + 1 : 3), soon ? 3000 * (tries + 1) : 30000);
    };
    try {
      DB.collection('picks').onSnapshot(snap => {
        if (snap.metadata && snap.metadata.fromCache) return;
        const there = {}; snap.docs.forEach(d => { there[d.id] = record(d.data()); });
        const first = !ready; ready = true;
        Q.forEach(q => {
          const d = there[q.id], strange = d && d.at !== stored[q.id] && !(made[q.id] && made[q.id].has(d.at));
          if (strange) { stored[q.id] = d.at; take(q, d); }
          if ((first || strange) && waits(q)) write(q);
        });
        paint(); tell();
      }, fail);
    } catch (e) { fail(e); }
  }
  function connect() {
    const use = window.claude && window.claude.use ? window.claude.use('db') : null;
    if (use) setTimeout(() => { if (!ready) { asking = false; tell(); } }, 10000);
    Promise.resolve(use).catch(() => null).then(db => { DB = db || null; if (!DB) asking = false; tell(); if (DB) listen(0); });
    addEventListener('online', flush); addEventListener('pagehide', flush);
  }

  /* ---------------------------------------------------------------- one question */
  function answer(q) {
    const r = q.radios.find(x => x.checked), pick = r ? r.value : '', typed = q.ta.value.trim().replace(/\s*\n\s*/g, ' '), need = !q.options || pick === OTHER;
    return { pick, typed, need, done: need ? !!typed : !!pick };
  }
  /* `3: blue`, or `2: B, A week of history. Note: fine` */
  function line(q) {
    const a = answer(q); if (a.need) return q.id + ': ' + a.typed;
    const text = plain(q.options[+a.pick].text);
    return q.id + ': ' + LETTER(+a.pick) + ', ' + text + (a.typed ? (/[.!?]$/.test(text) ? ' ' : '. ') + T('noteLabel') + ': ' + a.typed : '');
  }
  function draw(q) {
    const n = 'q-' + q.id, box = q.el = el('article', 'qp-q'); box.id = n; q.radios = [];
    const h = el('h3', 'q-title', ...rich(q.text)); h.id = n + '-h';
    box.append(el('div', 'qp-qh', el('span', 'q-id', q.id), h));
    q.old = el('div', 'qp-old'); q.old.hidden = true; box.append(q.old);
    if (q.context) box.append(el('div', 'qp-part', ...paras(q.context)));
    if (q.about) box.append(el('p', 'q-hint', T('about') + ' ' + q.about.join(', ')));
    const now = q.now && el('div', 'qp-part', lbl('now'), ...paras(q.now));
    const adv = q.advice && el('div', 'qp-part qp-adv', lbl('advice'), ...paras(q.advice), ...(q.reason ? [lbl('reason'), ...paras(q.reason)] : []));
    if (now || adv) box.append(el('div', 'qp-pair', now, adv));
    if (q.options) {
      const opt = (value, key, text, advised) => {
        const r = el('input'); r.type = 'radio'; r.name = n; r.value = value; r.autocomplete = 'off'; q.radios.push(r);
        return el('label', 'opt' + (key ? '' : ' oth'), r, key && el('span', 'okey', key), el('span', 'ot', el('span', '', ...rich(text))), advised && el('span', 'prop', T('advised')));
      };
      box.append(el('fieldset', '', el('legend', 'd-lbl', T('options')), el('div', 'q-opts', ...q.options.map((o, i) => opt(String(i), LETTER(i), o.text, o.advised)), opt(OTHER, '', T('other')))));
      box.querySelector('fieldset').setAttribute('aria-describedby', h.id);
    }
    q.ta = el('textarea', 'tx'); q.ta.id = n + '-t'; q.ta.rows = 2; q.ta.autocomplete = 'off'; q.ta.setAttribute('aria-describedby', h.id);
    q.lab = el('label'); q.lab.htmlFor = q.ta.id;
    q.ta.addEventListener('input', () => { q.typing = true; }); q.ta.addEventListener('blur', () => { q.typing = false; if (held[q.id]) setTimeout(() => { letIn(q); paint(); tell(); }, 0); });
    q.field = el('div', 'qp-field', q.lab, q.ta); box.append(q.field);
    box.addEventListener('input', () => { changed(q); letIn(q); at(q); paint(); });
    return box;
  }

  /* ---------------------------------------------------------------- the whole page */
  const text = () => Q.filter(q => answer(q).done).map(line).join('\n');
  function paint() {
    let n = 0;
    Q.forEach(q => {
      const a = answer(q); if (a.done) n++;
      q.el.classList.toggle('done', a.done); q.field.classList.toggle('need', a.need && !a.done); q.ta.required = a.need; if (q.was) q.note.hidden = a.done;
      const l = T(a.need ? 'answer' : 'note'); if (q.lab.textContent !== l) q.lab.textContent = l;
    });
    G.forEach(g => { g.count.textContent = T('groupCount', { n: g.items.filter(q => answer(q).done).length, all: g.items.length }); });
    const c = T('count', { n, all: Q.length }); if ($('qp-count').textContent !== c) $('qp-count').textContent = c;
    const b = $('qp-box'); b.value = text(); b.rows = Math.min(12, Math.max(3, n + 1));
    filter();
  }

  /* Unanswered only. The question at hand stays, also once it is answered, until the reader goes on to another one: its note
     can still be written. What leaves above the reader does not move the page under them. */
  const only = $('qp-only'); let here = null, next = null;
  function filter(still) {
    const at = still && still.el.getBoundingClientRect().top;
    Q.forEach(q => { q.el.hidden = only.checked && q !== here && q !== next && answer(q).done; });
    G.forEach(g => { g.el.hidden = g.items.every(q => q.el.hidden); });
    $('qp-all').hidden = !(only.checked && Q.every(q => answer(q).done));
    if (still) { const by = still.el.getBoundingClientRect().top - at; if (by) scrollBy({ top: by, behavior: 'instant' }); }
  }
  const go = q => { if (q !== here) { here = q; if (only.checked) filter(q); } };
  only.addEventListener('change', () => { here = next = null; filter(); });
  /* A press is finished before anything leaves the page, or it would land on what moved under it. */
  let down = false;
  const settle = () => { if (!down && next) { const q = next; next = null; go(q); } };
  const at = q => { next = q; setTimeout(settle, 0); };
  const release = () => setTimeout(() => { down = false; settle(); }, 0);
  addEventListener('pointerdown', () => { down = true; }, true); addEventListener('pointerup', release, true); addEventListener('pointercancel', release, true);
  $('qp-main').addEventListener('focusin', e => { const b = e.target.closest('.qp-q'); if (b) at(Q.find(q => q.el === b)); });

  $('qp-next').addEventListener('click', () => {
    const q = Q.find(x => !answer(x).done); if (!q) return say(T('allDone'));
    next = null; here = q; filter();
    (answer(q).need ? q.ta : q.radios[0]).focus({ preventScroll: true });
    q.el.scrollIntoView({ block: 'start', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
  });
  /* ---------------------------------------------------------------- Done: the answers go to Claude as a comment on this page */
  const HOLDS = 4096, size8 = s => new TextEncoder().encode(s).length;
  const letters = s => typeof Intl === 'object' && Intl.Segmenter ? [...new Intl.Segmenter().segment(s)].map(x => x.segment) : [...s];
  /* a comment takes no control characters and no half of a character */
  const clean = s => (s.toWellFormed ? s.toWellFormed() : s).replace(/[\u0000-\u0009\u000B-\u001F\u007F-\u009F\u2028\u2029]/g, ' ');
  /* One line for each question: `2: B, A week of history | typed: fine`, or `3: typed: blue`, or `4: nothing picked | typed: hm` for
     one that is still open and has a text. What the reader typed comes after
     "typed: ", so the words of an option are never taken for theirs: an option is sent without the sign that parts the two, and no
     answer holds a line break. */
  function saying(q) {
    const a = answer(q), pick = a.need ? '' : !a.pick ? T('sendNoPick') : LETTER(+a.pick) + ', ' + clean(plain(q.options[+a.pick].text)).replace(/\|/g, '/'), start = q.id + ': ' + pick;
    return { id: q.id, text: start + (a.typed ? (pick ? ' | ' : '') + T('sendTyped') + clean(a.typed) : ''), picked: pick ? start.length : 0 };
  }
  /* The lines as texts of at most `room` bytes. A line that is longer goes on in the next text, under its number again. */
  function split(lines, room) {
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
  /* a text without a pick leaves the question open, and is sent all the same */
  const begun = q => { const a = answer(q); return !a.done && !!a.typed; };
  function messages() {
    const lines = [...Q.filter(q => answer(q).done), ...Q.filter(begun)].map(saying), open = Q.filter(q => !answer(q).done).map(q => q.id);
    lines.push({ id: '', picked: 0, text: open.length ? T('sendOpen', { list: open.join(', ') }) : T('sendAll') });
    const head = (i, n) => T('sendHead', { part: n > 1 ? T('sendPart', { i, n }) : '' }) + '\n', parts = split(lines, HOLDS - size8(head(9999, 9999)));
    return parts.map((p, i) => head(i + 1, parts.length) + p);
  }

  const bar = $('qp-bar'), size = () => document.documentElement.style.setProperty('--qp-bar', bar.offsetHeight + 'px');
  /* Copying is offered only where sending is not possible, or did not work. */
  const byHand = on => { $('qp-copy').hidden = $('qp-hand').hidden = !on; size(); };
  let api = null, thread = '', busy = false, last = '';
  /* a call that may never answer is given four seconds */
  const soon = p => Promise.race([p, new Promise((_, no) => setTimeout(() => no({ code: 'off', early: true }), 4000))]);
  const reach = Promise.resolve(window.claude && window.claude.use ? window.claude.use('comments') : null).catch(() => null).then(c => { api = c; return c; });
  reach.then(c => c ? c.canSendToClaude().catch(() => 'off') : 'off').then(can => { if (can !== 'available' && !busy) byHand(true); });
  /* codes with which it is sure that the comment was not posted; any other failure leaves that open */
  const SURE = ['consent_required', 'forbidden', 'invalid', 'transform_error', 'not_found', 'rate_limited', 'claude_unavailable', 'thread_limit', 'reply_limit', 'not_granted', 'capability_disabled', 'capability_removed'];
  const GONE = ['not_found', 'reply_limit'];
  $('qp-done').addEventListener('keydown', e => { if (e.repeat) e.preventDefault(); });
  $('qp-done').addEventListener('click', async () => {
    if (busy) return;
    if (!Q.some(q => answer(q).done || begun(q))) return say(T('sentNone'));
    if (messages().join('\n') === last) return say(T('sentAlready'));
    busy = true; last = ''; $('qp-done').setAttribute('aria-disabled', 'true'); say(T('sending'), true);
    let sent = 0, all = messages();
    /* what is not saved yet is saved first; a store that does not answer holds the message up for three seconds at most */
    await Promise.race([flush(), new Promise(res => setTimeout(res, 3000))]);
    all = messages(); const n = Q.filter(q => answer(q).done).length;
    try {
      const c = api || await Promise.race([reach, new Promise(res => setTimeout(res, 4000))]);
      const can = c ? await soon(c.canSendToClaude().catch(() => 'off')) : 'off'; if (can !== 'available') throw { code: can, early: true };
      for (const text of all) { const got = await c.sendToClaude(thread ? { threadId: thread, text } : { anchor: await soon(c.anchorFor($('qp-title'))), text }); thread = got.threadId; sent++; }
      last = all.join('\n'); byHand(false);
      say(T(n ? 'sent' : 'sentTexts', { n, all: Q.length }) + (messages().join('\n') === last ? '' : ' ' + T('sentBefore')), true);
    } catch (e) {
      const code = e && e.code || '', sure = !!(e && e.early) || SURE.includes(code); if (GONE.includes(code)) thread = '';
      const what = T(sent ? (sure ? 'sentPart' : 'sentPartUnsure') : (sure ? 'sentNothing' : 'sentUnsure'), { n: sent, all: all.length });
      byHand(true); say(what + ' ' + (T('why_' + code) || T('why')), true);
    }
    busy = false; $('qp-done').removeAttribute('aria-disabled');
  });

  $('qp-copy').addEventListener('click', async () => {
    const b = $('qp-box'), n = Q.filter(q => answer(q).done).length, half = Q.filter(q => { const a = answer(q); return !a.done && (a.pick || a.typed); }).map(q => q.id);
    const left = half.length ? ' ' + T('started', { list: half.join(', ') }) : '';
    if (!n) return say(T('copiedNone') + left);
    let ok = false;
    try { await navigator.clipboard.writeText(b.value); ok = true; } catch (e) {
      const was = document.activeElement; b.focus({ preventScroll: true }); b.select();
      try { ok = document.execCommand('copy'); } catch (x) {}
      if (ok && was) was.focus({ preventScroll: true }); else b.scrollIntoView({ block: 'center' });
    }
    say(ok ? T('copied', { n, all: Q.length }) + left : T('copyFailed'));
  });
  /* what stays is there until the reader goes on */
  let tt = 0, stays = false;
  function say(s, stay) { const t = $('toast'); t.textContent = s; t.hidden = !s; clearTimeout(tt); stays = !!stay; if (!stay) tt = setTimeout(() => { t.hidden = true; }, 8000); }
  const goesOn = e => { if (stays && !busy && !$('toast').contains(e.target)) { stays = false; $('toast').hidden = true; } };
  $('qp-main').addEventListener('input', goesOn); $('qp-main').addEventListener('click', goesOn);

  /* ---------------------------------------------------------------- start */
  $('qp-title').textContent = D.title;
  $('qp-intro').append(...rich(D.intro)); $('qp-intro').hidden = !D.intro;
  const facts = [['', T('version', { n: D.version })]].concat(D.facts.map(f => [f.label || T('fact' + f.k.charAt(0).toUpperCase() + f.k.slice(1)), f.value]));
  $('qp-facts').append(...facts.map(([k, v]) => el('li', '', k && el('span', 'cl', k), el('span', 'cv', v)))); $('qp-facts').hidden = false;
  $('qp-how').append(...[].concat(S.how).map(s => el('li', '', s)));
  [['qp-only-l', 'only'], ['qp-next', 'next'], ['qp-all', 'allDone'], ['qp-done', 'done'], ['qp-copy', 'copy'], ['qp-hand-h', 'handTitle'], ['qp-hand-p', 'handHint']].forEach(([i, k]) => { $(i).textContent = T(k); });
  $('qp-bar').setAttribute('aria-label', T('barRegion'));
  D.sections.forEach(s => {
    const g = { items: s.items, count: el('span') };
    g.el = el('section', 'card qp-g', el('header', '', el('h2', '', s.name), g.count, s.note && el('p', '', ...rich(s.note))), ...s.items.map(q => { Q.push(q); return draw(q); }));
    G.push(g); $('qp-main').append(g.el);
  });
  const mine = read(); Q.forEach(q => { const d = record(mine[q.id]); if (d) R[q.id] = d; restore(q); });
  paint(); tell(); connect();
  addEventListener('storage', e => { if (e.key === KEY) { const v = read(); Q.forEach(q => { const d = record(v[q.id]); if (d && (!R[q.id] || d.at > R[q.id].at)) take(q, d); }); paint(); } });

  size(); addEventListener('resize', size);
  /* the questions of the page are ids of it too: "question 2" in a text says what question 2 asks */
  const ids = Object.assign({}, D.glossary && D.glossary.ids);
  Q.forEach(q => { const was = ids[q.id]; ids[q.id] = { kind: 'question', label: T('question'), title: plain(q.text), also: was ? [was].concat(was.also || []) : [] }; });
  bfTips($('app'), { contract: 'glossary/1', ids }, { old: T('tipOld'), top: () => bar.getBoundingClientRect().bottom });
  window.__ready = true;
}
