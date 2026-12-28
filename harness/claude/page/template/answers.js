/* Answering questions, shared by the question page and the kit of an article: the options, Other and the text, what is kept of an answer,
   and Done, which sends the answers to Claude. It needs send.js. It gives no gate an answer and has no word for one.
     const A = bfAnswers({ key, Q, T, el, rich, named, cls, on });
   `key` names the copy in this browser. `Q` is a list of questions {id, text, options: [{text, letter, advised}], about}, which the page may
   still fill before start(). A question without options is answered in words. An option without a letter gets A, B, C by its place.
   `T(name, values)` gives a word of questions.json. `el` and `rich` make elements, and text goes in as text. `named(q)` is the start of the
   ids of its elements and `cls` the class of each part. `on` holds what the page does:
     place()            the element of the page that the comment stands on
     changed(q)         the reader changed the answer of q
     paint()            an answer came from elsewhere, or was sent
     saving(text, how)  the save status in words, and as one of: saved, saving, loading, local, none, not
     say(text, stay)    the page tells the reader something. It stays with `stay`
     byHand(on)         sending is not possible or failed, so copying is offered, or no longer
     others()           ids of questions that the page shows and that cannot be answered on it. Optional
   It gives control(q, box, under), start(), answer(q), sent(q), begun(q), text(), done(button), copy(button, box) and busy(). */
const bfAnswers = ({ key: KEY, Q, T, el, rich, named, cls, on }) => {
  const OTHER = 'other', plain = s => String(s).replace(/`/g, ''), LETTER = (q, i) => q.options[i].letter || String.fromCharCode(65 + i);

  /* ---------------------------------------------------------------- the answers, and the copy in this browser
     R holds one record for each question, by its id: {question, letter, option, other, text, answered, at, asked, options, was, sent}.
     `option` is the text of the pick and `text` what the reader typed. `asked` and `options` say what the answer was given to, and
     `sent` is the line that Done sent of it last. The same record is a document of the collection "picks" in the page's database. What
     comes from there or from the browser is data from outside: only the known fields of the known kinds are taken. */
  const str = x => typeof x === 'string' ? x : '', time = x => { const d = new Date(typeof x === 'string' || typeof x === 'number' ? x : NaN); return isNaN(d) ? '' : d.toISOString(); };
  const record = d => d && typeof d === 'object' && time(d.at) ? Object.assign({ question: str(d.question), letter: str(d.letter), option: str(d.option), other: d.other === true, text: str(d.text), answered: d.answered === true,
    at: time(d.at), asked: str(d.asked), options: Array.isArray(d.options) ? d.options.filter(x => typeof x === 'string') : [] }, d.was && typeof d.was === 'object' ? { was: { asked: str(d.was.asked), answer: str(d.was.answer) } } : {}, str(d.sent) ? { sent: d.sent } : {}) : null;
  const read = () => { try { const v = JSON.parse(localStorage.getItem(KEY) || '{}'); return v && typeof v === 'object' ? v : {}; } catch (e) { return {}; } };
  /* an id may be any word, also one that every object of the language has */
  const none = () => Object.create(null);
  const R = none(), setOf = l => JSON.stringify([...(l || [])].sort()), offered = q => (q.options || []).map(o => o.text);
  let kept = true; try { localStorage.setItem(KEY + '-try', '1'); localStorage.removeItem(KEY + '-try'); } catch (e) { kept = false; }
  /* only the question at hand is written, so two open tabs do not undo each other's answers */
  function keep(q) {
    const all = read(); all[q.id] = R[q.id];
    try { localStorage.setItem(KEY, JSON.stringify(all)); } catch (e) { kept = false; }
  }
  /* What the reader changed here since the store last had it: the pick, the text, and the time of the record before that. */
  const own = none();
  function changed(q) {
    const a = answer(q), other = a.pick === OTHER, was = R[q.id], o = own[q.id] = own[q.id] || { base: was ? was.at : '' }, now = Math.max(Date.now(), was ? Date.parse(was.at) + 1 : 0);
    R[q.id] = record({ question: q.id, letter: a.pick && !other ? LETTER(q, +a.pick) : '', option: other ? T('other') : a.pick ? q.options[+a.pick].text : '', other, text: q.ta.value, answered: a.done, at: now, asked: q.text, options: offered(q), was: q.was, sent: was && was.sent });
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
  const held = none(), sameAsk = (a, b) => a.asked === b.asked && setOf(a.options) === setOf(b.options), after = (...t) => new Date(Math.max(...t.map(Date.parse)) + 1).toISOString();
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
  const timer = none(), writing = none(), stored = none(), made = none(), stuck = new Set();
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
    const how = !ready && !asking ? (kept ? 'local' : 'none') : lost.length ? 'not' : !ready ? 'loading' : open.length ? 'saving' : 'saved';
    on.saving(how === 'not' ? T('saveNot', { list: lost.join(', ') }) : T({ local: 'saveLocal', none: 'saveNone', loading: 'saveLoading', saving: 'saving', saved: 'saved' }[how]), how);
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
        const there = none(); snap.docs.forEach(d => { there[d.id] = record(d.data()); });
        const first = !ready; ready = true;
        Q.forEach(q => {
          const d = there[q.id], strange = d && d.at !== stored[q.id] && !(made[q.id] && made[q.id].has(d.at));
          if (strange) { stored[q.id] = d.at; take(q, d); }
          if ((first || strange) && waits(q)) write(q);
        });
        on.paint(); tell();
      }, fail);
    } catch (e) { fail(e); }
  }
  function start() {
    const mine = read(); Q.forEach(q => { const d = record(mine[q.id]); if (d) R[q.id] = d; restore(q); });
    on.paint(); tell();
    const use = window.claude && window.claude.use ? window.claude.use('db') : null;
    if (use) setTimeout(() => { if (!ready) { asking = false; tell(); } }, 10000);
    Promise.resolve(use).catch(() => null).then(db => { DB = db || null; if (!DB) asking = false; tell(); if (DB) listen(0); });
    addEventListener('online', flush); addEventListener('pagehide', flush);
    addEventListener('storage', e => { if (e.key === KEY) { const v = read(); Q.forEach(q => { const d = record(v[q.id]); if (d && (!R[q.id] || d.at > R[q.id].at)) take(q, d); }); on.paint(); } });
    post.can().then(can => { if (can !== 'available' && !busy) on.byHand(true); });
  }

  /* ---------------------------------------------------------------- one question */
  function answer(q) {
    const r = q.radios.find(x => x.checked), pick = r ? r.value : '', typed = q.ta.value.trim().replace(/\s*\n\s*/g, ' '), need = !q.options || pick === OTHER;
    return { pick, typed, need, done: need ? !!typed : !!pick };
  }
  /* The controls of a question: `old` for an earlier answer, and `parts`, the options and the text. `box` is the element of the page that holds
     them. What `under(option)` gives stands under the label of that option and not in it, so that opening, scrolling or copying it picks nothing. */
  function control(q, box, under) {
    const n = named(q), by = n + '-h', parts = []; q.radios = [];
    q.old = el('div', cls.old); q.old.hidden = true;
    if (q.options) {
      const opt = (value, letter, text, advised, below) => {
        const r = el('input'); r.type = 'radio'; r.name = n; r.value = value; r.autocomplete = 'off'; q.radios.push(r);
        const l = el('label', cls.option + (letter ? '' : ' ' + cls.other), r, letter && el('span', cls.letter, letter), el('span', cls.text, el('span', '', ...rich(text))), advised && el('span', cls.advised, T('advised')));
        return below ? el('div', cls.shown, l, ...below) : l;
      };
      const set = el('fieldset', '', el('legend', cls.legend, T('options')), el('div', cls.options, ...q.options.map((o, i) => opt(String(i), LETTER(q, i), o.text, o.advised, under && under(o))), opt(OTHER, '', T('other'))));
      set.setAttribute('aria-describedby', by); parts.push(set);
    }
    q.ta = el('textarea', cls.area); q.ta.id = n + '-t'; q.ta.rows = 2; q.ta.autocomplete = 'off'; q.ta.setAttribute('aria-describedby', by);
    q.lab = el('label'); q.lab.htmlFor = q.ta.id;
    q.ta.addEventListener('input', () => { q.typing = true; }); q.ta.addEventListener('blur', () => { q.typing = false; if (held[q.id]) setTimeout(() => { letIn(q); on.paint(); tell(); }, 0); });
    q.field = el('div', cls.field, q.lab, q.ta); parts.push(q.field);
    box.addEventListener('input', () => { changed(q); letIn(q); on.changed(q); });
    return { old: q.old, parts };
  }
  /* What the controls say about themselves: whether the text is needed, and whether the earlier answer is still in the way. */
  function show(q) {
    const a = answer(q); q.field.classList.toggle('need', a.need && !a.done); q.ta.required = a.need; if (q.was) q.note.hidden = a.done;
    const l = T(a.need ? 'answer' : 'note'); if (q.lab.textContent !== l) q.lab.textContent = l;
    return a;
  }

  /* ---------------------------------------------------------------- the answers to copy: `3: blue`, or `2: B, A week of history. Note: fine`.
     Pasted into the chat they are the reader's words, so "Note" is fixed, and the data has no word for it here. */
  function line(q) {
    const a = answer(q); if (a.need) return q.id + ': ' + a.typed;
    const text = bfSend.flat(plain(q.options[+a.pick].text));
    return q.id + ': ' + LETTER(q, +a.pick) + ', ' + text + (a.typed ? (/[.!?]$/.test(text) ? ' ' : '. ') + 'Note: ' + a.typed : '');
  }
  const text = () => Q.filter(q => answer(q).done).map(line).join('\n');

  /* ---------------------------------------------------------------- Done: the answers go to Claude as a comment on this page */
  const { clean, messages: inParts } = bfSend, flat = s => clean(s).replace(/\s*\n\s*/g, ' ');
  /* One line for each question: `2: B, A week of history | typed: fine`, or `3: typed: blue`, or `4: nothing picked | typed: hm` for
     one that is still open and has a text. What the reader typed comes after
     "typed: ". An option that names the record its question is about leads its line, `Keep D-12 (1: A) | typed: fine`, because the
     engine reads a line by the id it starts with. So the words of an option are never taken for theirs: an option is sent without the sign that parts the two, and no
     answer and no option holds a line break. */
  function saying(q) {
    const a = answer(q), pick = a.need ? '' : !a.pick ? T('sendNoPick') : LETTER(q, +a.pick) + ', ' + flat(plain(q.options[+a.pick].text)).replace(/\|/g, '/'),
      leads = !a.need && !!a.pick && (q.about || []).some(id => q.options[+a.pick].text.split(/[^A-Za-z0-9_.-]+/).includes(id)),
      start = leads ? pick.slice(3) + ' (' + q.id + ': ' + pick[0] + ')' : q.id + ': ' + pick;
    return { id: q.id, text: start + (a.typed ? (pick ? ' | ' : '') + T('sendTyped') + clean(a.typed) : ''), picked: pick ? start.length : 0 };
  }
  /* a text without a pick leaves the question open, and is sent all the same */
  const begun = q => { const a = answer(q); return !a.done && !!a.typed; };
  const saidNow = () => [...Q.filter(q => answer(q).done), ...Q.filter(begun)];
  const sent = q => answer(q).done && !!R[q.id] && R[q.id].sent === saying(q).text;
  function messages() {
    const lines = saidNow().map(saying), open = Q.filter(q => !answer(q).done).map(q => q.id).concat(on.others ? on.others() : []);
    lines.push({ id: '', picked: 0, text: open.length ? T('sendOpen', { list: open.join(', ') }) : T('sendAll') });
    return inParts(lines, T);
  }

  /* Copying is offered only where sending is not possible, or did not work. */
  let busy = false, last = '';
  const post = bfSend.to(on.place), buttons = [], wait = is => buttons.forEach(b => { if (is) b.setAttribute('aria-disabled', 'true'); else b.removeAttribute('aria-disabled'); });
  async function send() {
    if (busy) return;
    if (!saidNow().length) return on.say(T('sentNone'));
    if (messages().join('\n') === last) return on.say(T('sentAlready'));
    busy = true; last = ''; wait(true); on.say(T('sending'), true);
    /* what is not saved yet is saved first; a store that does not answer holds the message up for three seconds at most */
    await Promise.race([flush(), new Promise(res => setTimeout(res, 3000))]);
    const all = messages(), said = saidNow().map(q => [q, saying(q).text]), n = Q.filter(q => answer(q).done).length, { sent: arrived, code, sure } = all.every(bfSend.isAnswers) ? await post.send(all) : { sent: 0, code: '', sure: true };
    if (arrived === all.length) {
      last = all.join('\n'); on.byHand(false);
      said.forEach(([q, l]) => { if (R[q.id] && R[q.id].sent !== l) { R[q.id] = Object.assign({}, R[q.id], { sent: l, at: after(R[q.id].at) }); keep(q); later(q); } });
      on.paint();
      on.say(T(n ? 'sent' : 'sentTexts', { n, all: Q.length }) + (messages().join('\n') === last ? '' : ' ' + T('sentBefore')), true);
    } else {
      const what = T(arrived ? (sure ? 'sentPart' : 'sentPartUnsure') : (sure ? 'sentNothing' : 'sentUnsure'), { n: arrived, all: all.length });
      on.byHand(true); on.say(what + ' ' + (T('why_' + code) || T('why')), true);
    }
    busy = false; wait(false);
  }
  /* a held key is one press */
  function done(b) { buttons.push(b); b.addEventListener('keydown', e => { if (e.repeat) e.preventDefault(); }); b.addEventListener('click', send); }

  function copy(button, b) {
    button.addEventListener('click', async () => {
      const n = Q.filter(q => answer(q).done).length, half = Q.filter(q => { const a = answer(q); return !a.done && (a.pick || a.typed); }).map(q => q.id);
      const left = half.length ? ' ' + T('started', { list: half.join(', ') }) : '';
      if (!n) return on.say(T('copiedNone') + left);
      let ok = false; b.value = text();
      try { await navigator.clipboard.writeText(b.value); ok = true; } catch (e) {
        const was = document.activeElement, hid = b.hidden; b.hidden = false; b.focus({ preventScroll: true }); b.select();
        try { ok = document.execCommand('copy'); } catch (x) {}
        if (ok && was) { b.hidden = hid; was.focus({ preventScroll: true }); } else b.scrollIntoView({ block: 'center' });
      }
      on.say(ok ? T('copied', { n, all: Q.length }) + left : T('copyFailed'));
    });
  }
  return { control, show, start, answer, begun, sent, text, done, copy, busy: () => busy };
};
