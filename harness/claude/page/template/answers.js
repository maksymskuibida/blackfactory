/* Answering questions, shared by the question page and the kit of an article: the options, Other and the text, what is kept of an answer,
   and Done, which sends the answers to Claude. It needs send.js. It gives no gate an answer and has no word for one.
     const A = bfAnswers({ key, Q, T, el, rich, named, cls, on });
   `key` names the copy in this browser. `Q` is a list of questions {id, text, options: [{text, letter, advised, why}], about, several, follows}, which the page may
   still fill before start(). A question without options is answered in words. An option without a letter gets A, B, C by its place.
   With `several` any number of options can be picked. `follows: {question, option}` makes it a follow-up: it is asked only while that option of that
   question is picked. While it is not, it counts as neither answered nor open and is not sent, and its answer is kept for the day the pick returns.
   `T(name, values)` gives a word of questions.json. `el` and `rich` make elements, and text goes in as text. `named(q)` is the start of the
   ids of its elements and `cls` the class of each part. `on` holds what the page does:
     place()            the element of the page that the comment stands on
     changed(q)         the reader changed the answer of q
     paint()            an answer came from elsewhere, or was sent
     saving(text, how)  the save status in words, and as one of: saved, saving, loading, local, none, not
     say(text, stay)    the page tells the reader something. It stays with `stay`
     byHand(on)         sending is not possible or failed, so copying is offered, or no longer
     others()           ids of questions that the page shows and that cannot be answered on it. Optional
   It gives control(q, box, under), start(), answer(q), sent(q), begun(q), text(), done(button), copy(button, box), busy(), and shown(q), whether q is asked now. */
const bfAnswers = ({ key: KEY, Q, T, el, rich, named, cls, on }) => {
  const OTHER = 'other', plain = s => String(s).replace(/`/g, ''), LETTER = (q, i) => q.options[i].letter || String.fromCharCode(65 + i);

  /* ---------------------------------------------------------------- the answers, and the copy in this browser
     R holds one record for each question, by its id: {question, letter, option, other, text, answered, at, asked, options, was, sent}.
     `option` is the text of the pick and `text` what the reader typed. Where several can be picked, `several` is true and `picks` holds the text of each pick, while `letter`
     and `option` name them all in one text. Other is then one pick among them: `own` holds its answer and `text` the note. `asked` and `options` say what the answer was given to, and
     `sent` is what Done sent of it last, a line for each pick. The same record is a document of the collection "picks" in the page's database. What
     comes from there or from the browser is data from outside: only the known fields of the known kinds are taken. */
  const str = x => typeof x === 'string' ? x : '', texts = x => Array.isArray(x) ? x.filter(t => typeof t === 'string') : [], time = x => { const d = new Date(typeof x === 'string' || typeof x === 'number' ? x : NaN); return isNaN(d) ? '' : d.toISOString(); };
  const record = d => d && typeof d === 'object' && time(d.at) ? Object.assign({ question: str(d.question), letter: str(d.letter), option: str(d.option), other: d.other === true, text: str(d.text), answered: d.answered === true,
    at: time(d.at), asked: str(d.asked), options: texts(d.options) }, d.several === true ? { several: true, picks: texts(d.picks), own: str(d.own) } : {}, d.was && typeof d.was === 'object' ? { was: { asked: str(d.was.asked), answer: str(d.was.answer) } } : {}, str(d.sent) ? { sent: d.sent } : {}) : null;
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
    const a = answer(q), other = a.other, was = R[q.id], o = own[q.id] = own[q.id] || { base: was ? was.at : '' }, now = Math.max(Date.now(), was ? Date.parse(was.at) + 1 : 0);
    R[q.id] = record({ question: q.id, letter: a.picks.map(i => LETTER(q, i)).join(', '), option: a.picks.map(i => q.options[i].text).concat(other ? T('other') : []).join('; '), other, text: q.ta.value, answered: a.done, at: now, asked: q.text, options: offered(q), several: !!q.several, picks: a.picks.map(i => q.options[i].text), own: q.own ? q.own.value : '', was: q.was, sent: was && was.sent });
    if (R[q.id].option !== (was ? was.option : '') || other !== !!(was && was.other)) o.pick = true;
    if (R[q.id].text !== (was ? was.text : '')) o.text = true;
    if ((R[q.id].own || '') !== (was && was.own || '')) o.own = true;
    keep(q); later(q);
  }
  /* An answer counts for the text and the options it was given to. When either changed, or one pick became several, the question is open again and what was
     answered stands beside it, also while a new answer is written. The order of the options is no change. */
  function restore(q) {
    const v = R[q.id] || {}, picks = v.several ? v.picks : v.other || !v.option ? [] : [v.option], typed = v.text || '', pick = picks.concat(v.other && v.own ? v.own : []).join('; ');
    const same = v.asked === q.text && setOf(v.options) === setOf(offered(q)) && !!v.several === !!q.several;
    q.was = same || !(pick || v.other || typed.trim()) ? v.was : { asked: v.asked, answer: [pick, pick && typed ? T('noteLabel') + ': ' + typed : typed].filter(Boolean).join('. ') || T('other') };
    q.radios.forEach(r => { r.checked = same && (r.value === OTHER ? v.other : picks.includes(q.options[+r.value].text)); });
    [[q.ta, typed], [q.own, v.own || '']].forEach(([e, t]) => { const now = same ? t : ''; if (e && e.value !== now) e.value = now; });
    q.old.textContent = ''; q.old.hidden = !q.was;
    if (q.was) q.old.append(q.note = el('p', '', T('changed')), el('p', '', T('wasAsked') + ': ' + plain(q.was.asked)), el('p', '', T('wasAnswered') + ': ' + plain(q.was.answer)));
  }
  /* A record from elsewhere (d). The newer one wins, except for what the reader changed here and the store does not have yet: the
     pick and the text are held against d each by itself, so neither wipes out the other. While the reader is in a field they typed
     in, d waits until they type on or leave it. */
  const held = none(), sameAsk = (a, b) => a.asked === b.asked && !!a.several === !!b.several && setOf(a.options) === setOf(b.options), after = (...t) => new Date(Math.max(...t.map(Date.parse)) + 1).toISOString();
  function take(q, d) {
    const mine = R[q.id], o = own[q.id];
    if (mine && d.at === mine.at) return;
    if (mine && o) {
      const both = sameAsk(d, mine) && d.at > o.base, pick = both && !o.pick, text = both && !o.text, its = both && !o.own && d.several;
      R[q.id] = Object.assign({}, mine, pick ? Object.assign({ letter: d.letter, option: d.option, other: d.other }, d.several ? { picks: d.picks } : {}) : {}, text ? { text: d.text } : {}, its ? { own: d.own } : {}, { at: after(d.at, mine.at) });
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
    const on = q.radios.filter(x => x.checked).map(x => x.value), other = on.includes(OTHER), picks = on.filter(x => x !== OTHER).map(Number);
    const said = e => e.value.trim().replace(/\s*\n\s*/g, ' '), typed = said(q.ta), need = !q.options || other;
    /* `own` is an answer in their own words and `note` what they wrote beside it. With one pick both come from one field, and Other says which it is. */
    const own = !need ? '' : said(q.own || q.ta), note = q.own || !need ? typed : '';
    return { picks, other, own, note, need, done: need ? !!own : !!picks.length };
  }
  /* A follow-up is asked while its option is picked, and the question of that option is asked itself. */
  function shown(q) {
    if (!q.follows) return true;
    const of = Q.find(x => x.id === q.follows.question);
    return !!of && shown(of) && answer(of).picks.some(i => of.options[i].text === q.follows.option);
  }
  const asked = () => Q.filter(shown);
  /* The controls of a question: `old` for an earlier answer, and `parts`, the options and the text. `box` is the element of the page that holds
     them. What `under(option)` gives stands under the label of that option and not in it, so that opening, scrolling or copying it picks nothing. */
  function control(q, box, under) {
    const n = named(q), by = n + '-h', parts = []; q.radios = [];
    q.old = el('div', cls.old); q.old.hidden = true;
    if (q.options) {
      const opt = (value, letter, text, advised, below, why) => {
        const r = el('input'); r.type = q.several ? 'checkbox' : 'radio'; r.name = n; r.value = value; r.autocomplete = 'off'; q.radios.push(r);
        const l = el('label', cls.option + (letter ? '' : ' ' + cls.other), r, letter && el('span', cls.letter, letter), el('span', cls.text, el('span', '', ...rich(text)), why && el('small', '', ...rich(why))), advised && el('span', cls.advised, T('advised')));
        return below ? el('div', cls.shown, l, ...below) : l;
      };
      const set = el('fieldset', '', el('legend', cls.legend, T(q.several ? 'optionsSeveral' : 'options')), el('div', cls.options, ...q.options.map((o, i) => opt(String(i), LETTER(q, i), o.text, o.advised, under && under(o), o.why)), opt(OTHER, '', T('other'))));
      set.setAttribute('aria-describedby', by); parts.push(set);
    }
    const field = end => {
      const ta = el('textarea', cls.area); ta.id = n + end; ta.rows = 2; ta.autocomplete = 'off'; ta.setAttribute('aria-describedby', by);
      const lab = el('label'); lab.htmlFor = ta.id;
      ta.addEventListener('input', () => { q.typing = true; }); ta.addEventListener('blur', () => { q.typing = false; if (held[q.id]) setTimeout(() => { letIn(q); on.paint(); tell(); }, 0); });
      const all = el('div', cls.field, lab, ta); parts.push(all); return { ta, lab, all };
    };
    /* Beside several picks Other is one of them, so its answer has a field of its own above the note. */
    if (q.several) { const o = field('-o'); o.lab.textContent = T('answer'); q.own = o.ta; q.ownField = o.all; }
    const f = field('-t'); q.ta = f.ta; q.lab = f.lab; q.field = f.all;
    box.addEventListener('input', () => { changed(q); letIn(q); on.changed(q); });
    return { old: q.old, parts };
  }
  /* What the controls say about themselves: whether the text is needed, and whether the earlier answer is still in the way. */
  function show(q) {
    const a = answer(q), needs = q.own || q.ta; (q.ownField || q.field).classList.toggle('need', a.need && !a.done); needs.required = a.need; if (q.was) q.note.hidden = a.done;
    if (q.ownField) q.ownField.hidden = !a.other;
    const l = T(a.need && !q.own ? 'answer' : 'note'); if (q.lab.textContent !== l) q.lab.textContent = l;
    return a;
  }

  /* Whether an option names a record that its question is about: the engine reads such a line as an answer to that record. */
  const leads = (q, i) => (q.about || []).some(id => q.options[i].text.split(/[^A-Za-z0-9_.-]+/).includes(id));
  /* One line for each pick, in their order, and one for an answer of their own beside picks. A note stands once, behind the last pick, or behind the answer of
     their own when that is alone: `3: typed: The tides. Note: fine`. A line that
     answers a record is read alone, so each of those holds the note: a condition in it is never lost to one of them. */
  function lines(q, pick, own) {
    const a = answer(q), out = a.picks.map((i, n) => pick(i, n === a.picks.length - 1 || leads(q, i) ? a.note : ''));
    if (a.own) return out.concat(own(a.note && !out.length ? noted(a.own, a.note) : a.own, true));
    return out.length ? out : [own(a.note, false)];
  }
  const noted = (text, note) => text + (note ? (/[.!?]$/.test(text) ? ' ' : '. ') + 'Note: ' + note : '');

  /* ---------------------------------------------------------------- the answers to copy: `3: blue`, or `2: B, A week of history. Note: fine`.
     They hold what Done sends, also of a question that is still open. An answer of their own beside options is marked, `2: typed: A page for tools`, or its first word could be taken for a letter.
     Pasted into the chat they are the reader's words, so "Note" is fixed, and the data has no word for it here. */
  const line = q => lines(q, (i, note) => q.id + ': ' + LETTER(q, i) + ', ' + noted(bfSend.flat(plain(q.options[i].text)), note),
    (own, isAnswer) => q.id + ': ' + (!isAnswer ? noted(T('sendNoPick'), own) : (q.options ? T('sendTyped') : '') + own)).join('\n');
  const text = () => saidNow().map(line).join('\n');

  /* ---------------------------------------------------------------- Done: the answers go to Claude as a comment on this page */
  const { clean, messages: inParts } = bfSend, flat = s => clean(s).replace(/\s*\n\s*/g, ' ');
  /* One line for each pick: `2: B, A week of history | typed: fine`, or `3: typed: blue`, or `4: nothing picked | typed: hm` for
     one that is still open and has a text. Several picks of one question are several lines with its number. What the reader typed comes after
     "typed: ". An option that names the record its question is about leads its line, `Keep D-12 (1: A) | typed: fine`, because the
     engine reads a line by the id it starts with. So the words of an option are never taken for theirs: an option is sent without the sign that parts the two, and no
     answer and no option holds a line break. */
  function saying(q) {
    const one = (start, typed) => ({ id: q.id, text: start + (typed ? ' | ' + T('sendTyped') + clean(typed) : ''), picked: start.length });
    return lines(q, (i, typed) => {
      const text = flat(plain(q.options[i].text)).replace(/\|/g, '/'), at = q.id + ': ' + LETTER(q, i);
      return one(leads(q, i) ? text + ' (' + at + ')' : at + ', ' + text, typed);
    }, (typed, isAnswer) => isAnswer ? { id: q.id, text: q.id + ': ' + T('sendTyped') + clean(typed), picked: 0 } : one(q.id + ': ' + T('sendNoPick'), typed));
  }
  const said = q => saying(q).map(l => l.text).join('\n');
  /* a text without a pick, or picks beside an Other without its text, leave the question open and are sent all the same */
  const begun = q => { const a = answer(q); return !a.done && (!!a.note || !!a.picks.length); };
  const saidNow = () => [...asked().filter(q => answer(q).done), ...asked().filter(begun)];
  const sent = q => answer(q).done && !!R[q.id] && R[q.id].sent === said(q);
  function messages() {
    const lines = saidNow().flatMap(saying), open = asked().filter(q => !answer(q).done).map(q => q.id).concat(on.others ? on.others() : []);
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
    const parts = messages(), all = asked().length, now = saidNow().map(q => [q, said(q)]), n = asked().filter(q => answer(q).done).length, { sent: arrived, code, sure } = parts.every(bfSend.isAnswers) ? await post.send(parts) : { sent: 0, code: '', sure: true };
    if (arrived === parts.length) {
      last = parts.join('\n'); on.byHand(false);
      now.forEach(([q, l]) => { if (R[q.id] && R[q.id].sent !== l) { R[q.id] = Object.assign({}, R[q.id], { sent: l, at: after(R[q.id].at) }); keep(q); later(q); } });
      on.paint();
      on.say(T(n ? 'sent' : 'sentTexts', { n, all }) + (messages().join('\n') === last ? '' : ' ' + T('sentBefore')), true);
    } else {
      const what = T(arrived ? (sure ? 'sentPart' : 'sentPartUnsure') : (sure ? 'sentNothing' : 'sentUnsure'), { n: arrived, all: parts.length });
      on.byHand(true); on.say(what + ' ' + (T('why_' + code) || T('why')), true);
    }
    busy = false; wait(false);
  }
  /* a held key is one press */
  function done(b) { buttons.push(b); b.addEventListener('keydown', e => { if (e.repeat) e.preventDefault(); }); b.addEventListener('click', send); }

  function copy(button, b) {
    button.addEventListener('click', async () => {
      const n = asked().filter(q => answer(q).done).length, half = asked().filter(q => { const a = answer(q); return !a.done && (a.picks.length || a.other || a.note); }).map(q => q.id);
      const left = half.length ? ' ' + T('started', { list: half.join(', ') }) : '';
      if (!saidNow().length) return on.say(T('copiedNone') + left);
      let ok = false; b.value = text();
      try { await navigator.clipboard.writeText(b.value); ok = true; } catch (e) {
        const was = document.activeElement, hid = b.hidden; b.hidden = false; b.focus({ preventScroll: true }); b.select();
        try { ok = document.execCommand('copy'); } catch (x) {}
        if (ok && was) { b.hidden = hid; was.focus({ preventScroll: true }); } else b.scrollIntoView({ block: 'center' });
      }
      on.say(ok ? T('copied', { n, all: asked().length }) + left : T('copyFailed'));
    });
  }
  return { control, show, start, answer, begun, sent, text, done, copy, shown, busy: () => busy };
};
