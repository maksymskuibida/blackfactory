/* Design page: one template and one data file. The data is the JSON in #dp-data, and every word of the page chrome comes
   from its "strings": a word that is missing is empty, and its element is left out.
   Behaviour: a read mark per item (Unread, Changed, Read), a Read toggle, Mark all read per section, Unread only (on until
   the reader turns it off, and what they chose is kept), Like this and Not like this with reasons, a note that is never required, an answer on an
   item with options, a save status and a theme switch. With Unread only on, an item leaves the list the moment it is
   read, also when Like this or an answer made it read. An item you still work on (Not like this, Something else, a
   note) stays until you press anywhere outside it. One with an open question, or that waits for an answer of its own, stays.
   Marks are stored with the artifact: collection "marks", one document per item, named by the item id. A mark keeps the
   hash of the text it was made on, so an item whose text changed comes back as unread and an old judgement is shown as
   old. Without the store the marks stay in this browser and are sent when the store answers on a later visit.
   The page of a gate has Approve and Reject at its end, which send the reader's word to Claude. That of a design or a look takes no answer to a question:
   it says that the question is still open. */
{
  const D = JSON.parse(document.getElementById('dp-data').textContent);
  const STR = D.strings || {};
  const KEY = 'dp-' + (D.key || 'page');
  const $ = (s, r) => (r || document).querySelector(s), $$ = (s, r) => [...(r || document).querySelectorAll(s)];
  const esc = s => String(s == null ? '' : s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const T = (k, v) => { let s = STR[k]; if (typeof s !== 'string') return ''; if (v) Object.keys(v).forEach(n => { s = s.split('{' + n + '}').join(String(v[n])); }); return s; };
  const N = (k, n, v) => T(n === 1 && typeof STR[k + 'One'] === 'string' ? k + 'One' : k, Object.assign({ n }, v || {}));
  const put = (el, text) => { if (!el) return; if (el.textContent !== (text || '')) { el.textContent = text || ''; tips(el); } el.hidden = !text; };

  /* ---------------------------------------------------------------- the data: items and the places a text can point to */
  const ITEMS = [], BY = {}, ANCH = {};
  const slug = id => String(id).replace(/[^A-Za-z0-9]+/g, '-');
  (D.sections || []).forEach((s, i) => {
    s._id = 's' + (i + 1);
    (s.groups || []).forEach((g, j) => {
      g._id = g.id ? 'g-' + slug(g.id) : s._id + '-g' + (j + 1);
      if (g.id) ANCH[g.id] = g._id;
      (g.items || []).forEach(it => { it._sec = s; it._dom = 'i-' + slug(it.id); ITEMS.push(it); BY[it.id] = it; ANCH[it.id] = it._dom; });
    });
  });
  /* Every id gets a tooltip with its kind and title: from the glossary of the data, and the items and groups of this page
     from the page itself where the glossary says nothing of them. */
  const NAMES = { contract: 'glossary/1', ids: Object.assign({}, D.glossary && D.glossary.ids) };
  const cut = s => { const l = String(s).split('\n')[0]; return l.length > 120 ? l.slice(0, 117).replace(/\s+\S*$/, '') + '...' : l; };
  ITEMS.forEach(it => { if (!NAMES.ids[it.id]) NAMES.ids[it.id] = { kind: it.kind, label: it.kind.charAt(0).toUpperCase() + it.kind.slice(1), title: cut(it.text) }; });
  (D.sections || []).forEach(s => (s.groups || []).forEach(g => { if (g.id && g.name && T('group') && !NAMES.ids[g.id]) NAMES.ids[g.id] = { kind: 'group', label: T('group'), title: cut(g.name) }; }));
  /* a time in a row that the engine wrote is shown by the clock of the reader. The texts of a promise stay as they were approved */
  const clock = (it, el) => { if (D.press && it._sec.engine && !it.approve && !/^(change|fix)$/.test(it.kind)) bfTimes(el); };
  function tips(el) { if (el) bfTips(el, NAMES, { top: () => $('#bar').getBoundingClientRect().bottom }); }
  const itemsOf = s => (s.groups || []).reduce((a, g) => a.concat(g.items || []), []);
  /* a section that stands folded holds notes: nobody is asked to read them, so they are not counted */
  const COUNTED = ITEMS.filter(it => !it._sec.folded);

  /* An id of this page inside a text becomes a jump to it. Text between backticks is shown as code. Nothing else is read into a text. */
  const IDS = Object.keys(ANCH).sort((a, b) => b.length - a.length).map(x => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const IDRE = IDS.length ? new RegExp('(^|[^A-Za-z0-9-])(' + IDS.join('|') + ')(?![A-Za-z0-9]|[.-][0-9])', 'g') : null;
  function linked(raw, self) {
    if (!IDRE) return esc(raw);
    let out = '', last = 0, m; IDRE.lastIndex = 0;
    while ((m = IDRE.exec(raw))) {
      const id = m[2], at = m.index + m[1].length;
      if (id === self) continue;
      out += esc(raw.slice(last, at)) + '<a class="d-ref" href="#' + esc(ANCH[id]) + '" data-goto="' + esc(ANCH[id]) + '">' + esc(id) + '</a>';
      last = at + id.length;
    }
    return out + esc(raw.slice(last));
  }
  function rich(text, self, plain) {
    const parts = String(text == null ? '' : text).split('`');
    if (parts.length % 2 === 0) { const tail = parts.pop(); parts[parts.length - 1] += '`' + tail; }
    return parts.map((p, i) => i % 2 ? '<code>' + esc(p) + '</code>' : plain ? esc(p) : linked(p, self)).join('');
  }
  const paras = (text, self) => String(text).split('\n').filter(l => l.trim()).map(l => '<p>' + rich(l.trim(), self) + '</p>').join('');
  const lbl = k => T(k) ? '<span class="d-lbl">' + esc(T(k)) + '</span>' : '';
  const tone = v => ((Math.max(1, v) - 1) % 9) + 1;
  const CHEV = '<svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true"><path d="M5 2.5 9.5 7 5 11.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';
  const FLAG = '<svg width="11" height="12" viewBox="0 0 11 12" aria-hidden="true"><path d="M1.6 11V1.3M1.6 1.7h7.3L7.2 4.2l1.7 2.5H1.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>';

  /* ---------------------------------------------------------------- questions
     How each stands is found by the page tool. The page of a design or a look gate takes no answer, because one could change what the yes is about. */
  const STANDS = D.stands || {}, ASKS_NOTHING = !!D.press && !/^final gate /.test(D.press.gate);
  const isOpen = id => { const s = STANDS[id]; return !!s && !!s.open && !answerOf(id) && (ASKS_NOTHING || !!(BY[id].options || []).length || !noteOf(id).trim()); };
  const openQuestions = () => ITEMS.filter(it => (STANDS[it.id] || {}).asks && isOpen(it.id)).length;
  /* an entry that needs an answer of its own says so with the part "waits: you" */
  const isWaiting = id => isOpen(id) || (BY[id].facts || []).some(f => f.k === 'waits' && /^you$/i.test(f.value));

  /* ---------------------------------------------------------------- marks */
  const ALL = 'shown', only = () => (view.M[ALL] || {}).all !== true;
  const held = new Set(), off = {}, noteOpen = new Set();
  const now = () => new Date().toISOString();
  const mk = id => M[id] || (M[id] = {});
  const stateOf = id => { const m = M[id]; return !m || m.read !== true ? 'unread' : m.read_h === BY[id].h ? 'read' : 'changed'; };
  /* a judgement or an answer counts while the text is the one it was made on */
  const pickOf = id => { const m = M[id]; return m && m.pick && m.pick_h === BY[id].h ? { value: m.pick, why: Array.isArray(m.why) ? m.why : [] } : { value: '', why: [] }; };
  const answerOf = id => { const m = M[id]; return !ASKS_NOTHING && m && m.answer && m.answer_h === BY[id].h ? m.answer : ''; };
  const noteOf = id => { const m = M[id]; return m && typeof m.note === 'string' ? m.note : ''; };
  const readFields = id => ({ read: true, read_h: BY[id].h, read_v: D.version, read_at: now() });
  const unreadFields = () => ({ read: false, read_h: '', read_v: D.version, read_at: now() });
  /* what the read mark of an item was, to put it back on Undo: with a time of its own, so the mark it takes back cannot outrank it */
  const readWas = id => { const m = M[id] || {}, was = { read: m.read === true, read_h: m.read_h || '', read_v: m.read_v || D.version }; return () => Object.assign({ read_at: now() }, was); };

  /* What the store holds is data from outside: only the known fields of the known kinds are taken. */
  const TEXTS = ['read_h', 'read_at', 'pick', 'pick_h', 'pick_at', 'note', 'note_h', 'note_at', 'answer', 'answer_text', 'answer_h', 'answer_at'];
  const NUMS = ['read_v', 'pick_v', 'note_v', 'answer_v'];
  function clean(v) {
    const o = {}; if (!v || typeof v !== 'object') return o;
    if (typeof v.read === 'boolean') o.read = v.read;
    TEXTS.forEach(k => { if (typeof v[k] === 'string') o[k] = v[k]; });
    NUMS.forEach(k => { if (typeof v[k] === 'number' && isFinite(v[k])) o[k] = v[k]; });
    if (Array.isArray(v.why)) o.why = v.why.filter(x => typeof x === 'string').slice(0, 20);
    return o;
  }
  /* the fields that belong together: the newer kind wins as a whole */
  const KINDS = { read: ['read', 'read_h', 'read_v', 'read_at'], pick: ['pick', 'why', 'pick_h', 'pick_v', 'pick_at'], note: ['note', 'note_h', 'note_v', 'note_at'], answer: ['answer', 'answer_text', 'answer_h', 'answer_v', 'answer_at'] };
  const store = bfStore({ key: KEY, name: 'marks', known: id => !!BY[id], clean, kinds: KINDS, paint: () => paint(), status: () => paintStatus() });
  const M = store.M, change = store.change;
  const view = bfStore({ key: KEY + '-view', name: 'view', known: id => id === ALL, clean: v => v && typeof v === 'object' ? Object.assign({}, typeof v.all === 'boolean' ? { all: v.all } : {}, typeof v.all_at === 'string' ? { all_at: v.all_at } : {}) : {}, kinds: { all: ['all', 'all_at'] }, paint: () => paint(), status: () => paintStatus() });

  function setRead(id, on, r) {
    const was = stateOf(id), back = readWas(id);
    change(id, on ? readFields(id) : unreadFields());
    held.delete(id); paint();
    if (on && was !== 'read' && r && r.hidden) say(T('markedRead'), T('markUnread'), () => { change(id, back()); paint(); });
  }
  /* A judgement or an answer also marks the item read, and a read item leaves the list at once. It stays only while you
     still work on it (the reasons of Not like this, the note of Something else, a note you write, a mark you took back),
     and then goes with the next press anywhere outside it. */
  function judge(id, fields, read, stay, r) {
    const was = stateOf(id), back = readWas(id);
    if (read && was !== 'read') Object.assign(fields, readFields(id));
    if (stay) held.add(id); else held.delete(id);
    change(id, fields); paint();
    if (!stay && was !== 'read' && r && r.hidden) say(T('markedRead'), T('markUnread'), () => { change(id, back()); paint(); });
  }
  const setPick = (id, value, why, r) => judge(id, { pick: value, why: value === 'not' ? why : [], pick_h: BY[id].h, pick_v: D.version, pick_at: now() }, !!value, value !== 'like', r);
  function setAnswer(id, key, r) {
    const it = BY[id], v = answerOf(id) === key ? '' : key, o = (it.options || []).find(x => x.key === v);
    judge(id, { answer: v, answer_text: v === 'other' ? T('otherOption') : o ? o.text : '', answer_h: it.h, answer_v: D.version, answer_at: now() }, !!v, !v || v === 'other', r);
    if (v === 'other') { noteOpen.add(id); paintRow(r); const ta = $('textarea[data-note]', r); if (ta) ta.focus(); }
  }

  /* ---------------------------------------------------------------- the page, made from the data */
  function head() {
    const cr = $('#dp-crumbs'), crumbs = (D.crumbs || []).filter(Boolean), ver = T('version', { n: D.version });
    cr.innerHTML = crumbs.map((c, i) => '<span' + (i === crumbs.length - 1 ? ' class="here"' : '') + '>' + esc(c) + '</span>').join('<span class="sep">\u203A</span>') +
      (ver ? '<span class="status info"><i></i>' + esc(ver) + '</span>' : '');
    cr.hidden = !cr.innerHTML;
    $('#dp-title').textContent = D.title || '';
    const intro = $('#dp-intro'); /* the commits or records that a warning is about stand in a fold right under it, and never the warning */
    const under = l => (D.which || []).filter(w => w.under === l).map(w => '<details class="d-more"><summary>' + esc(T(w.of === 'records' ? 'whichRecords' : 'whichCommits')) + '</summary><div class="d-morein"><p>' + rich(w.lines) + '</p></div></details>').join('');
    /* On the page of a gate the first line says which gate it is, and each one behind it is something to know before the answer. */
    const top = l => '<span class="d-top">' + rich(l) + '</span>' + under(l), [first, ...more] = String(D.intro || '').split('\n');
    intro.innerHTML = top(first) + (more.length && D.press ? '<span class="d-lbl">' + esc(T('cautions')) + '</span>' : '') + more.map(top).join(''); intro.hidden = !D.intro; if (D.press) bfTimes(intro);
    const cap = k => k.charAt(0).toUpperCase() + k.slice(1);
    const facts = (D.facts || []).map(f => {
      const label = f.k ? T('fact' + cap(f.k)) : f.label;
      return f.value ? '<li>' + (label ? '<span class="cl">' + esc(label) + '</span> ' : '') + '<span class="cv">' + rich(f.value) + '</span></li>' : '';
    }).join('');
    const fl = $('#dp-facts'); fl.innerHTML = facts; fl.hidden = !facts; if (T('factsLabel')) fl.setAttribute('aria-label', T('factsLabel'));
    put($('#dp-ask-l'), T('gateLabel')); $('#dp-ask-q').innerHTML = rich(D.gate || ''); $('#dp-ask').hidden = !D.gate;

    const bar = $('#bar'); if (T('barRegion')) bar.setAttribute('aria-label', T('barRegion'));
    $('#bar-label').textContent = D.title || '';
    put($('#unreadOnly'), T('unreadOnly')); $('#bar-show').textContent = T('show');

    const anyAppr = ITEMS.some(it => it.approve), anyPick = ITEMS.some(it => (it.options || []).some(o => o.pick));
    const key = [
      [T('unread') && '<span class="rd-mark unread">' + esc(T('unread')) + '</span>', T('keyUnread')],
      [T('changed') && '<span class="rd-mark changed">' + esc(T('changed')) + '</span>', T('keyChanged')],
      [T('read') && '<span class="rd-mark read">' + esc(T('read')) + '</span>', T('keyRead')],
      [anyAppr && T('approve') && '<span class="d-appr">' + FLAG + '<span>' + esc(T('approve')) + '</span></span>', T('keyApprove')],
      [anyPick && T('proposed') && '<em class="d-prop">' + esc(T('proposed')) + '</em>', T('keyProposed')]
    ].filter(k => k[0]);
    const kl = $('#dp-key'); kl.innerHTML = key.map(k => '<li>' + k[0] + (k[1] ? '<span>' + esc(k[1]) + '</span>' : '') + '</li>').join('');
    kl.hidden = !key.length; if (T('keyLabel')) kl.setAttribute('aria-label', T('keyLabel'));
  }

  /* a row whose id holds a hash shows the promise it is about, or no id */
  const shortId = id => BY[id] && BY[id].label !== undefined ? BY[id].label : id;
  function changes() {
    const box = $('#dp-changes'), log = D.log || [];
    const live = ids => (ids || []).filter(id => ANCH[id]);
    const go = ids => '<span class="rv-go">' + ids.map(id => '<a href="#' + esc(ANCH[id]) + '" data-goto="' + esc(ANCH[id]) + '">' + esc(shortId(id) || id) + '</a>').join('') + '</span>';
    const one = e => {
      const tag = '<span class="rv-tag tx-r' + tone(e.version) + '">' + esc(T('revTag', { n: e.version })) + '</span>';
      let h = (e.lines || []).map(l => '<li class="rv-item">' + tag + '<span class="rv-what">' + rich(l) + '</span></li>').join('');
      [['changesNew', live(e.new)], ['changesChanged', live(e.changed)]].forEach(([k, ids]) => { if (ids.length && T(k)) h += '<li class="rv-item">' + tag + '<span class="rv-what">' + esc(T(k)) + '</span>' + go(ids) + '</li>'; });
      if ((e.removed || []).length && T('changesRemoved')) h += '<li class="rv-item">' + tag + '<span class="rv-what">' + esc(T('changesRemoved')) + '</span>' +
        e.removed.map(x => '<span class="rv-note">' + esc(x.id) + ' ' + esc(x.text) + '</span>').join('') + '</li>';
      return h;
    };
    const cur = log.find(e => e.version === D.version), curH = cur ? one(cur) : '';
    let h = curH && T('changesTitle', { n: D.version }) ? '<h2 class="rv-h" id="dp-changes-h">' + esc(T('changesTitle', { n: D.version })) + '</h2><ol class="rv-items">' + curH + '</ol>' : '';
    const old = log.filter(e => e.version !== D.version).map(one).filter(Boolean).map(x => '<ol class="rv-items">' + x + '</ol>').join('');
    if (old && T('changesEarlier')) h += '<details class="d-more rv-more"><summary>' + esc(T('changesEarlier')) + '</summary><div class="d-morein">' + old + '</div></details>';
    box.innerHTML = h; box.hidden = !h;
  }

  function optionsHtml(it) {
    const prop = T('proposed'), yours = T('yourAnswer'), mine = yours ? '<em class="yours">' + esc(yours) + '</em>' : '';
    let h = '<div class="d-opts" role="group"' + (T('options') ? ' aria-label="' + esc(T('options')) + '"' : '') + '>' + lbl('options');
    /* on a page that takes no answer they stand there to be read */
    if (ASKS_NOTHING) return h + it.options.map(o => '<div class="d-opt"><b>' + esc(o.key) + '</b><span>' + rich(o.text, it.id) + '</span>' + (o.pick && prop ? '<em class="d-prop">' + esc(prop) + '</em>' : '') + '</div>').join('') + '</div>';
    it.options.forEach(o => {
      h += '<button type="button" class="d-opt' + (o.pick ? ' pick' : '') + '" data-answer="' + esc(o.key) + '" aria-pressed="false"><b>' + esc(o.key) + '</b><span>' + rich(o.text, it.id, true) + '</span>' +
        (o.pick && prop ? '<em class="d-prop">' + esc(prop) + '</em>' : '') + mine + '</button>';
    });
    if (T('otherOption')) h += '<button type="button" class="d-opt other" data-answer="other" aria-pressed="false"><span>' + esc(T('otherOption')) + '</span>' + mine + '</button>';
    return h + '</div>';
  }
  function judgeHtml(it) {
    const reasons = (Array.isArray(STR.reasons) ? STR.reasons : []).filter(x => typeof x === 'string' && x);
    const b = (k, attr) => T(k) ? '<button type="button" class="d-pick" ' + attr + '>' + esc(T(k)) + '</button>' : '';
    return '<div class="d-jd"><div class="d-jd-acts">' + b('like', 'data-pick="like" aria-pressed="false"') + b('notLike', 'data-pick="not" aria-pressed="false"') + b('note', 'data-noteopen aria-expanded="false"') + '</div>' +
      (reasons.length ? '<div class="d-jd-why" data-whybox hidden>' + (T('whyAsk') ? '<span class="d-jd-l">' + esc(T('whyAsk')) + '</span>' : '') +
        reasons.map(w => '<button type="button" class="d-why" data-why="' + esc(w) + '" aria-pressed="false">' + esc(w) + '</button>').join('') + '</div>' : '') +
      '<div class="d-jd-note" data-notebox hidden><label class="d-lbl" for="n-' + it._dom + '">' + esc(T('note')) + '</label>' +
      '<textarea id="n-' + it._dom + '" data-note rows="2" placeholder="' + esc(T('noteHint')) + '"></textarea>' +
      '<span class="d-jd-foot"><span data-notestale hidden></span><span class="state" data-notestate aria-live="polite"></span></span></div></div>';
  }
  /* facts of an item: a short label and what it says, shown on the face of the item */
  function factsHtml(fs, id) {
    const h = (Array.isArray(fs) ? fs : []).map(f => f && f.value ? '<li>' + (f.label ? '<span class="cl">' + esc(f.label) + '</span> ' : '') + '<span class="cv">' + rich(String(f.value), id) + '</span></li>' : '').join('');
    return h ? '<ul class="ctx d-facts">' + h + '</ul>' : '';
  }
  /* a long text, any text of a closed section and every fold with a name of its own is written when it is first opened */
  const LONG = 1500;
  const foldHtml = (name, text, key, it) => {
    const late = it._sec.folded || key !== 'more' || text.length > LONG;
    return '<details class="d-more"' + (late ? ' data-late="' + key + '"' : '') + '><summary>' + esc(name) + '</summary><div class="d-morein">' + (late ? '' : paras(text, it.id)) + '</div></details>';
  };
  /* the numbers in `1, 4-6`, and nothing for no numbers */
  const numbers = text => {
    if (!text) return null;
    const out = new Set();
    text.split(',').forEach(x => { const [a, b] = x.split('-').map(Number); for (let n = a; n <= (b || a); n++) out.add(n); });
    return out;
  };
  /* lines of a text that the page holds once: those the fold is about, and the others of the same place beside them */
  function linesHtml(f, self) {
    const marks = numbers(f.marks), shown = numbers(f.shown);
    return ((D.texts || {})[f.of] || []).map((l, i) => {
      if (shown && !shown.has(i + 1)) return '';
      const beside = marks && !marks.has(i + 1);
      return '<p' + (beside ? ' class="d-beside"' : '') + '>' + (beside && T('beside') ? '<span class="d-lbl">' + esc(T('beside')) + '</span> ' : '') + rich(l, self) + '</p>';
    }).join('');
  }
  function fillFold(d) {
    const it = BY[d.closest('[data-item]').dataset.item], key = d.dataset.late;
    d.removeAttribute('data-late');
    const f = key === 'more' ? { text: it.more } : it.folds[key];
    $('.d-morein', d).innerHTML = f.of ? linesHtml(f, it.id) : paras(f.text, it.id);
    clock(it, $('.d-morein', d)); tips($('.d-morein', d));
  }
  /* the changed words of an edited promise, on the engine's own page of a final gate: what is gone struck out, what is new beside it */
  const plainFold = (name, body) => '<details class="d-more"><summary>' + esc(name) + '</summary><div class="d-morein">' + body + '</div></details>';
  function changedHtml(it) {
    const c = it.changed; if (!c) return '';
    /* the word of a mark, for who cannot see its look */
    const spoken = k => '<span class="ar-vh"> ' + esc(T(k)) + ' </span>';
    const piece = ([kind, words]) => kind === 'gone' ? '<del>' + spoken('markGone') + rich(words, it.id) + '</del>' : kind === 'new' ? '<ins>' + spoken('markNew') + rich(words, it.id) + '</ins>' : rich(words, it.id);
    let h = c.title ? '<p class="d-chgt">' + rich(c.title, it.id) + '</p>' : '';
    h += c.rows.map(r => '<p class="d-chg">' + r.map(piece).join(' ') + '</p>').join('');
    if (c.again) h += '<p class="d-chgn">' + esc(T('chgAbove')) + '</p>';
    else if (c.also.length) h += '<p class="d-chgn">' + rich(T('chgAlso', { ids: c.also.join(', ') }), it.id) + '</p>';
    const side = (k, lines) => lines.length ? '<div class="d-part"><span class="d-lbl">' + esc(T(k)) + '</span>' + lines.map(l => '<p>' + rich(l, it.id) + '</p>').join('') + '</div>' : '';
    return h + (it.full ? plainFold(T('chgFull'), side('chgBefore', it.full.was) + side('chgNow', it.full.now)) : '');
  }
  function itemHtml(it) {
    const id = it.id;
    let b = '<p class="d-one">' + rich(it.text, id) + '</p><p class="d-stale" data-stale hidden></p>';
    if (it.was && it.was.length) b += '<details class="d-more d-was" data-was hidden><summary></summary><div class="d-morein"></div></details>';
    b += factsHtml(it.why, id) + changedHtml(it) + factsHtml(it.facts, id);
    if (it.quote) b += '<figure class="d-quote">' + (T('quote') ? '<figcaption class="d-lbl">' + esc(T('quote')) + '</figcaption>' : '') + '<blockquote>' + paras(it.quote, id) + '</blockquote></figure>';
    if (it.problem) b += '<div class="d-part">' + lbl('problem') + paras(it.problem, id) + '</div>';
    if (it.options && it.options.length) b += optionsHtml(it);
    if (ASKS_NOTHING && (STANDS[id] || {}).asks && STANDS[id].open && T('stillOpen')) b += '<p class="d-open">' + esc(T('stillOpen')) + '</p>';
    if (it.state) b += '<div class="d-line">' + lbl('state') + paras(it.state, id) + '</div>';
    if (it.undo) b += '<div class="d-line">' + lbl('undo') + paras(it.undo, id) + '</div>';
    (it.code || []).forEach(c => { b += '<pre class="d-code"><code>' + esc(c) + '</code></pre>'; });
    (it.pictures || []).forEach(p => {
      if (!/^data:image\/(png|jpeg|gif|webp|svg\+xml);/.test(p.src || '')) return;
      b += '<figure class="d-pic"><div class="d-picin"><img src="' + esc(p.src) + '" alt="' + esc(p.alt || '') + '"></div>' + (p.alt ? '<figcaption>' + esc(p.alt) + '</figcaption>' : '') + '</figure>';
    });
    const links = (it.links || []).filter(l => /^https:\/\//.test(l.href || ''));
    if (links.length) b += '<div class="d-links">' + links.map(l => '<a class="d-link" href="' + esc(l.href) + '" target="_blank" rel="noopener noreferrer">' + esc(l.label || l.href) + '</a>').join('') + '</div>';
    if (it.more) b += foldHtml(T('more'), it.more, 'more', it);
    if (it.sources) b += plainFold(T('chgSources'), it.sources.map(l => '<p>' + rich(l, id) + '</p>').join(''));
    (it.folds || []).forEach((f, i) => {
      if (f.open) b += (f.name ? '<p class="d-own">' + rich(f.name, id) + '</p>' : '') + '<div class="d-old"><span class="d-lbl">' + esc(f.of) + '</span>' + linesHtml(f, id) + '</div>';
      else b += foldHtml(f.name, f.text, String(i), it);
    });
    const appr = it.approve && T('approve');
    const rev = it.since > 1 ? '<span class="rv-tag tx-r' + tone(it.since) + '">' + esc(T(it.born === it.since ? 'newIn' : 'changedIn', { n: it.since })) + '</span>' : '';
    const title = '<div class="rc-title gr-title"><span class="rd-mark unread"></span><span class="rc-id">' + esc(shortId(id)) + '</span>' +
      '<span class="d-kind"' + (appr ? ' title="' + esc(T('approve')) + '"' : '') + '>' + (it.approve ? FLAG : '') + esc(it.kind) + '</span>' +
      (appr ? '<span class="d-appr"><span>' + esc(T('approve')) + '</span></span>' : '') + rev +
      '<span class="d-acts">' + (T('read') ? '<button class="rd-toggle" type="button" aria-pressed="false" data-read>' + esc(T('read')) + '</button>' : '') + '</span></div>';
    return '<article class="d-it gr-rec' + (it.approve ? ' d-approve' : '') + '" id="' + it._dom + '" data-item="' + esc(id) + '" data-sec="' + it._sec._id + '" data-state="unread">' +
      title + '<div class="d-body">' + b + judgeHtml(it) + '</div></article>';
  }
  function sections() {
    const nav = $('#dp-nav'); if (T('navLabel')) nav.setAttribute('aria-label', T('navLabel'));
    $('ul', nav).innerHTML = D.sections.map(s => '<li><a href="#' + s._id + '" data-goto="' + s._id + '"><span>' + esc(s.name) + '</span><span class="d-navc" data-navc="' + s._id + '"></span></a></li>').join('');
    nav.hidden = D.sections.length < 2;
    $('#main').innerHTML = D.sections.map(s => {
      const its = itemsOf(s), appr = its.filter(it => it.approve).length;
      const groups = (s.groups || []).map(g => '<div class="d-grpw" data-grp id="' + g._id + '">' +
        (g.name || g.id ? '<h3 class="d-grp">' + (g.id ? '<span class="rc-id">' + esc(g.id) + '</span>' : '') + '<span class="d-grpn">' + esc(g.name) + '</span><span class="d-grpc" data-grpc></span></h3>' : '') +
        (g.note ? '<p class="d-sub">' + rich(g.note) + '</p>' : '') + (g.items || []).map(itemHtml).join('') + '</div>').join('');
      return '<section class="card gr-sec d-sec" id="' + s._id + '"><div class="sx-head"><h2 class="sx-h2"><button class="sx-fold" type="button" aria-expanded="' + !s.folded + '" aria-controls="' + s._id + '-b">' +
        '<span class="sx-chev">' + CHEV + '</span><span class="sx-name">' + esc(s.name) + '</span></button></h2>' +
        (T('markAll') ? '<button class="sx-mark" type="button" data-markall>' + esc(T('markAll')) + '</button>' : '') +
        '<div class="sx-counts">' + (its.length ? '<span>' + esc(N('items', its.length)) + '</span>' : '') + (appr && N('toApprove', appr) ? '<span class="d-apprc">' + FLAG + esc(N('toApprove', appr)) + '</span>' : '') + '<span data-unread></span></div></div>' + (s.face ? '<p class="d-sub">' + rich(s.face) + '</p>' : '') +
        '<div class="secbody" id="' + s._id + '-b"' + (s.folded ? ' hidden' : '') + '>' + (s.note ? '<p class="d-sub">' + rich(s.note) + '</p>' : '') + groups + '</div></section>';
    }).join('');
    const g = $('#dp-gate');
    g.innerHTML = lbl('gateLabel') + '<p class="d-gq">' + rich(D.gate || '') + '</p><ul class="d-tally">' + ['read', 'approve', 'answers', 'not', 'notes'].map(k => '<li data-t="' + k + '" hidden></li>').join('') + '</ul>' +
      (D.press ? pressHtml() : '') + [D.press ? (D.press.approve_later ? 'pressHowLater' : 'pressHow') : 'gateHow', 'gateMarks'].map(k => T(k) ? '<p class="d-gh">' + esc(T(k)) + '</p>' : '').join('');
    g.hidden = !D.gate;
  }

  /* ---------------------------------------------------------------- paint */
  let rows = [];
  function wasHtml(it, e) {
    const lab = { kind: 'kindLabel', quote: 'quote', more: 'more', problem: 'problem', undo: 'undo', state: 'state', options: 'options' };
    return Object.keys(e.diff || {}).map(k => {
      const v = e.diff[k]; let body = '';
      if (k === 'options') body = (v || []).length ? '<ul class="d-wasopts">' + v.map(o => '<li><b>' + esc(o.key) + '</b> ' + esc(o.text) + (o.pick && T('proposed') ? ' <em class="d-prop">' + esc(T('proposed')) + '</em>' : '') + '</li>').join('') + '</ul>' : '';
      else if (k === 'code') body = (v || []).map(c => '<pre class="d-code"><code>' + esc(c) + '</code></pre>').join('');
      else if (k === 'facts') body = factsHtml(v, it.id);
      else if (v) body = paras(v, it.id);
      return body ? '<div class="d-part">' + (lab[k] ? lbl(lab[k]) : '') + body + '</div>' : '';
    }).join('');
  }
  function paintRow(r) {
    const id = r.dataset.item, it = BY[id], st = stateOf(id), p = pickOf(id), m = M[id] || {}, ans = answerOf(id);
    if (r.dataset.state !== st) r.dataset.state = st;
    const mark = $('.rd-mark', r); mark.className = 'rd-mark ' + st; put(mark, T(st));
    $$('[data-read]', r).forEach(b => b.setAttribute('aria-pressed', String(st === 'read')));
    $$('[data-pick]', r).forEach(b => b.setAttribute('aria-pressed', String(p.value === b.dataset.pick)));
    $$('[data-why]', r).forEach(b => b.setAttribute('aria-pressed', String(p.why.includes(b.dataset.why))));
    $$('[data-answer]', r).forEach(b => b.setAttribute('aria-pressed', String(ans === b.dataset.answer)));
    const ta = $('textarea[data-note]', r), note = noteOf(id), typing = !!ta && document.activeElement === ta;
    if (ta && !typing && ta.value !== note) ta.value = note;
    const wb = $('[data-whybox]', r); if (wb) wb.hidden = p.value !== 'not';
    const open = !!note.trim() || noteOpen.has(id) || typing || p.value === 'not' || ans === 'other';
    const nb = $('[data-notebox]', r); if (nb) nb.hidden = !open;
    const no = $('[data-noteopen]', r); if (no) { no.setAttribute('aria-expanded', String(open)); no.classList.toggle('has', !!note.trim()); }
    /* a judgement or an answer made on an earlier text is shown as that, and does not count */
    const stale = [];
    if (m.pick && m.pick_h !== it.h) stale.push(T('stalePick', { n: m.pick_v || '', what: (m.pick === 'like' ? T('like') : T('notLike')) + (Array.isArray(m.why) && m.why.length ? ': ' + m.why.join(', ') : '') }));
    if (m.answer && m.answer_h !== it.h) stale.push(T('staleAnswer', { n: m.answer_v || '', what: m.answer_text || m.answer }));
    put($('[data-stale]', r), stale.filter(Boolean).join(' \u00B7 '));
    put($('[data-notestale]', r), note.trim() && m.note_h && m.note_h !== it.h ? T('staleNote', { n: m.note_v || '' }) : '');
    /* what the item said when you read it; for an item you never read, what the version before said */
    const wz = $('[data-was]', r);
    if (wz) {
      const e = (st === 'changed' && it.was.find(x => x.h === m.read_h)) || (st !== 'read' && it.since === D.version ? it.was[it.was.length - 1] : null);
      const k = e ? e.h : '';
      if (wz.dataset.k !== k) {
        wz.dataset.k = k;
        const body = e ? wasHtml(it, e) : '';
        $('summary', wz).textContent = [T('earlier'), e ? T('earlierOf', { n: e.v }) : ''].filter(Boolean).join(' \u00B7 ');
        $('.d-morein', wz).innerHTML = body; tips(wz); wz.hidden = !body || !T('earlier');
      }
    }
  }
  function tally() {
    const g = $('#dp-gate'); if (g.hidden) return;
    const appr = COUNTED.filter(it => it.approve), qs = ITEMS.filter(it => ASKS_NOTHING ? (STANDS[it.id] || {}).asks : (it.options || []).length), rd = l => l.filter(it => stateOf(it.id) === 'read').length;
    const set = (k, text, show) => put($('[data-t="' + k + '"]', g), show ? text : '');
    set('read', T('tallyRead', { read: rd(COUNTED), all: COUNTED.length }), true);
    set('approve', T('tallyApprove', { read: rd(appr), all: appr.length }), appr.length > 0);
    /* on a final gate nothing is said of questions while none is open */
    set('answers', T('tallyAnswers', { n: qs.filter(it => ASKS_NOTHING ? !isOpen(it.id) : answerOf(it.id)).length, all: qs.length }), qs.length > 0 && (ASKS_NOTHING || !D.press || openQuestions() > 0));
    set('not', N('tallyNot', ITEMS.filter(it => pickOf(it.id).value === 'not').length), true);
    set('notes', N('tallyNotes', ITEMS.filter(it => noteOf(it.id).trim()).length), true);
  }
  function paintStatus() {
    const sv = $('#savestat'); if (!sv) return;
    const { failed, busy, mode, synced, late } = store.state(), seen = view.state();
    /* until the store's first full answer the marks of earlier visits may be missing, and the status says so */
    const wait = mode === 'live' && !synced;
    const not = failed || seen.failed;
    const k = not ? 'fail' : busy || seen.busy || wait ? 'busy' : mode === 'live' ? 'ok' : '';
    const w = not ? T('saveFailed') : busy || seen.busy ? T('saving') : wait ? T(late ? 'notLoaded' : 'loading') : mode === 'live' ? T('saved') : mode === 'local' ? T('savedLocal') : '';
    sv.className = 'savestat ' + k; $('span', sv).textContent = w; sv.title = w;
  }
  function paint() {
    rows.forEach(paintRow);
    const n = COUNTED.length, read = COUNTED.filter(it => stateOf(it.id) === 'read').length, text = T('count', { read, all: n });
    put($('#bar-count'), text);
    const meter = $('.sb-meter');
    if (meter) { meter.setAttribute('aria-valuemax', n); meter.setAttribute('aria-valuenow', read); if (text) meter.setAttribute('aria-label', text); meter.classList.toggle('done', n > 0 && read === n); }
    const fill = $('.sb-track i'); if (fill) fill.style.width = (n ? 100 * read / n : 0) + '%';
    const left = l => l.filter(it => stateOf(it.id) !== 'read').length;
    D.sections.forEach(s => {
      const sec = document.getElementById(s._id), its = s.folded ? [] : itemsOf(s), un = left(its);
      put($('[data-unread]', sec), !its.length ? '' : un ? N('unreadCount', un) : T('allRead'));
      const mk2 = $('[data-markall]', sec); if (mk2) mk2.setAttribute('aria-disabled', String(un === 0));
      const c = $('[data-navc="' + s._id + '"]'); if (c) { c.textContent = un ? String(un) : ''; c.parentElement.classList.toggle('done', its.length > 0 && !un); }
      (s.folded ? [] : s.groups || []).forEach(g => { const el = $('#' + g._id + ' [data-grpc]'); if (el) { const u = left(g.items || []); el.textContent = u ? N('unreadCount', u) : T('allRead'); } });
    });
    tally(); paintStatus(); filter();
  }

  /* ---------------------------------------------------------------- Unread only: on until the reader turns it off */
  const uo = $('#unreadOnly'), hid = $('#bar-hidden');
  const typingIn = r => { const a = document.activeElement; return !!(a && a.tagName === 'TEXTAREA' && r.contains(a)); };
  const shown = r => !(only() && !off[r.dataset.sec] && stateOf(r.dataset.item) === 'read') || held.has(r.dataset.item) || typingIn(r) || isWaiting(r.dataset.item);
  function filter() {
    rows.forEach(r => { const h = !shown(r); if (r.hidden !== h) r.hidden = h; });
    $$('[data-grp]').forEach(g => { const its = $$('[data-item]', g); g.hidden = its.length > 0 && its.every(r => r.hidden); });
    uo.setAttribute('aria-pressed', String(only()));
    const n = rows.filter(r => r.hidden).length;
    hid.hidden = !n || !N('hidden', n); $('span', hid).textContent = N('hidden', n);
    /* when all of it is read and gone, the page says so where it stood */
    const all = n > 0 && COUNTED.every(it => stateOf(it.id) === 'read'), left = COUNTED.filter(it => isWaiting(it.id)).length;
    put($('#dp-allread'), all ? [T('allReadPage'), left ? N('allReadBut', left) : ''].filter(Boolean).join(' ') : '');
    $$('section.gr-sec').forEach(sec => {
      const c = $('.sx-counts', sec); if (!c) return;
      $$('.sx-hidden', c).forEach(b => b.remove());
      const its = $$('[data-item]', sec), h = its.filter(r => r.hidden).length;
      const add = (text, label, act) => {
        if (!text) return;
        const b = document.createElement('button'); b.type = 'button'; b.className = 'sx-hidden'; b.textContent = text; if (label) b.setAttribute('aria-label', label);
        b.addEventListener('click', () => { act(); filter(); const f = $('.sx-fold', sec); if (f) f.focus({ preventScroll: true }); }); c.appendChild(b);
      };
      if (h) add(N('hidden', h), T('showHidden', { name: ($('.sx-name', sec) || {}).textContent || '' }), () => { off[sec.id] = true; });
      else if (only() && off[sec.id] && its.some(r => stateOf(r.dataset.item) === 'read')) add(T('hideAgain'), '', () => { delete off[sec.id]; held.clear(); });
    });
  }
  const setOnly = on => { view.change(ALL, { all: !on, all_at: now() }); Object.keys(off).forEach(k => delete off[k]); held.clear(); filter(); };
  uo.addEventListener('click', () => setOnly(!only()));
  /* the button goes with what it showed, so the keyboard goes on at the one that hides it again */
  $('#bar-show').addEventListener('click', () => { setOnly(false); uo.focus({ preventScroll: true }); });

  function markAll(b) {
    if (b.getAttribute('aria-disabled') === 'true') return;
    const todo = $$('[data-item]', b.closest('section')).map(r => r.dataset.item).filter(id => stateOf(id) !== 'read');
    if (!todo.length) return;
    const before = {};
    todo.forEach(id => { before[id] = readWas(id); change(id, readFields(id)); held.delete(id); });
    paint();
    say(N('markedMany', todo.length), T('undoWord'), () => { todo.forEach(id => change(id, before[id]())); paint(); });
  }

  /* ---------------------------------------------------------------- one listener for every control */
  /* First, on every press: an item that stayed because you were working on it goes when the press is outside it. */
  document.addEventListener('click', e => {
    const r = e.target && e.target.closest ? e.target.closest('[data-item]') : null, keep = r ? r.dataset.item : '';
    let n = 0; held.forEach(id => { if (id !== keep) { held.delete(id); n++; } });
    if (n) filter();
  }, true);
  document.addEventListener('toggle', e => { const d = e.target; if (d.open && d.matches && d.matches('details[data-late]')) fillFold(d); }, true);
  document.addEventListener('click', e => {
    const t = e.target.closest('button, a, summary'); if (!t) return;
    const r = t.closest('[data-item]'), id = r && r.dataset.item;
    if (t.matches('[data-read]') && id) return setRead(id, stateOf(id) !== 'read', r);
    if (t.matches('[data-noteopen]') && id) {
      const was = t.getAttribute('aria-expanded') === 'true';
      if (was) noteOpen.delete(id); else { noteOpen.add(id); held.add(id); }
      paintRow(r); const nb = $('[data-notebox]', r), ta = $('textarea[data-note]', r); if (!was && ta && nb && !nb.hidden) ta.focus();
      return;
    }
    if (t.matches('[data-pick]') && id) { const p = pickOf(id), v = p.value === t.dataset.pick ? '' : t.dataset.pick; return setPick(id, v, v === 'not' ? p.why : [], r); }
    if (t.matches('[data-why]') && id) { const p = pickOf(id), w = t.dataset.why; return setPick(id, 'not', p.why.includes(w) ? p.why.filter(x => x !== w) : p.why.concat(w), r); }
    if (t.matches('[data-answer]') && id) return setAnswer(id, t.dataset.answer, r);
    if (t.matches('[data-goto]')) { e.preventDefault(); return goTo(t.dataset.goto); }
    if (t.matches('.sx-fold')) { const on = t.getAttribute('aria-expanded') !== 'true'; t.setAttribute('aria-expanded', String(on)); const b = document.getElementById(t.getAttribute('aria-controls')); if (b) b.hidden = !on; return; }
    if (t.matches('[data-markall]')) return markAll(t);
  });
  function wire(r) {
    const id = r.dataset.item, ta = $('textarea[data-note]', r); if (!ta) return;
    const st = $('[data-notestate]', r); let t = null, unsaved = false;
    const tell = w => { if (st) st.textContent = w; };
    const save = () => {
      const text = ta.value, f = { note: text, note_h: BY[id].h, note_v: D.version, note_at: now() };
      if (text.trim() && stateOf(id) !== 'read') Object.assign(f, readFields(id));
      tell(T('noteSaving')); held.add(id);
      change(id, f).then(ok => { if (!unsaved) tell(ok === true ? T('noteSaved') : ok === 'kept' ? T('savedLocal') : T('noteFailed')); });
      paint();
    };
    ta.addEventListener('input', () => { mk(id).note = ta.value; unsaved = true; held.add(id); tell(T('noteUnsaved')); clearTimeout(t); t = setTimeout(() => { unsaved = false; save(); }, 900); });
    ta.addEventListener('blur', () => { clearTimeout(t); if (unsaved) { unsaved = false; save(); } paintRow(r); });
  }

  /* ---------------------------------------------------------------- Approve and Reject, on the page of a gate that is open
     That of a design can have a third one between them, a yes that lets the build wait, and beside each yes stands what it starts.
     The engine wrote the sentences for this one page, and takes them only while it is the newest page of the gate. A first press
     says what it does, and a second one sends. The answers on this page that were not sent yet go first, as a message of their
     own, so that a "no" in one of them is about its own line and not about the gate. The notes go with those before a yes, and with a no they go in its
     own message, each with its item. */
  const PRESS = D.press, SENT = KEY + '-sent';
  const sentHere = () => { try { const v = JSON.parse(localStorage.getItem(SENT) || '{}'); return v && typeof v === 'object' ? v : {}; } catch (e) { return {}; } };
  const keepSent = v => { try { localStorage.setItem(SENT, JSON.stringify(Object.assign(sentHere(), v))); } catch (e) {} };
  function pressHtml() {
    const b = (what, word, cls) => '<button type="button" class="btn' + cls + '" data-press="' + what + '">' + esc(T(word)) + '</button>';
    const way = (what, word, cls, starts) => '<div class="d-press-way">' + b(what, word, cls).replace('>', ' aria-describedby="dp-starts-' + what + '">') + '<p class="d-gh" id="dp-starts-' + what + '">' + esc(starts) + '</p></div>';
    const first = PRESS.approve_later
      ? '<div class="d-press-ways" id="dp-press-1">' + way('approve', 'pressApprove', ' primary', D.yesStarts) + way('approve_later', 'pressApproveLater', '', D.yesStartsLater) + '<div class="d-press-no">' + b('reject', 'pressReject', '') + '</div></div>'
      : '<p class="d-gh">' + esc(D.yesStarts) + '</p><div class="d-press-acts" id="dp-press-1">' + b('approve', 'pressApprove', ' primary') + b('reject', 'pressReject', '') + '</div>';
    return '<div class="d-press" role="group" aria-label="' + esc(T('pressLabel')) + '">' + first +
      '<div class="d-press-ask" id="dp-press-2" hidden><p id="dp-press-says" tabindex="-1"></p>' +
      '<div class="d-jd-note" id="dp-press-n"><label class="d-lbl" for="dp-press-note">' + esc(T('pressNoteLabel')) + '</label><textarea id="dp-press-note" rows="3"></textarea></div>' +
      '<div class="d-press-acts"><button type="button" class="btn primary" data-press="send"></button>' + b('back', 'pressBack', '') + '</div></div>' +
      '<p class="d-press-state" id="dp-press-state" role="status"></p>' +
      '<div class="d-jd-note" id="dp-press-hand" hidden><label class="d-lbl" for="dp-press-copy">' + esc(T('pressCopy')) + '</label><textarea id="dp-press-copy" rows="3" readonly></textarea></div></div>';
  }
  /* `Q-1: B, A week of history | typed: fine`, or `N-2: Not like this (Wrong) | typed: too small`, for each item with an answer, a
     Not like this or a note on the text as it is now */
  function answers(without) {
    return ITEMS.map(it => {
      const { clean } = bfSend, alone = answerOf(it.id) !== 'other' && (without || !isNew(noteKey(it.id, noteOf(it.id).trim()))), id = it.id, m = M[id] || {}, a = answerOf(id), p = pickOf(id), o = (it.options || []).find(x => x.key === a), flat = s => clean(s).trim().replace(/\s*\n\s*/g, ' ');
      const said = [o ? o.key.toUpperCase() + ', ' + flat(o.text.replace(/`/g, '')) : a === 'other' ? T('otherOption') : '', p.value === 'not' ? T('notLike') + (p.why.length ? ' (' + p.why.join(', ') + ')' : '') : ''].filter(Boolean).join('; ').replace(/\|/g, '/');
      const note = alone ? '' : !m.note_h || m.note_h === it.h ? flat(noteOf(id)) : '', start = id + ': ' + said;
      return said || note ? { id, text: start + (note ? (said ? ' | ' : '') + T('sendTyped') + note : ''), picked: said ? start.length : 0, noted: note && noteOf(id).trim(), bare: said && a !== 'other' ? start : '' } : null;
    }).filter(Boolean);
  }
  const isNew = x => !(sentHere().lines || []).includes(x);
  const unsent = without => answers(without).filter(l => isNew(l.text));
  /* What is kept once lines arrived: each by itself and, for one with a note, the line without it and the note, so that a note goes once, with either button. It is
     what was sent, and not what the page says by then. */
  const wentOut = (lines, along = []) => keepSent({ lines: [...new Set([...(sentHere().lines || []), ...lines.flatMap(l => l.bare ? [l.text, l.bare] : [l.text]),
    ...lines.filter(l => l.noted).map(l => noteKey(l.id, l.noted)), ...along.map(x => noteKey(x.id, x.text))])] });
  /* the notes for a Reject, but not one that is the answer to a question: that goes with its question */
  const noteKey = (id, text) => 'note ' + id + ': ' + text, notes = () => ITEMS.filter(it => noteOf(it.id).trim() && answerOf(it.id) !== 'other' && isNew(noteKey(it.id, noteOf(it.id).trim())))
    .map(it => ({ id: it.id, title: cut(it.text.replace(/`/g, '')), text: noteOf(it.id).trim(), old: !!M[it.id].note_h && M[it.id].note_h !== it.h }));
  function wirePress() {
    const post = bfSend.to(() => $('#dp-title')), ask = $('#dp-press-2'), first = $('#dp-press-1'), send = $('[data-press="send"]'), note = $('#dp-press-note');
    let what = '', busy = false;
    const state = (text, hand) => { $('#dp-press-state').textContent = text; $('#dp-press-hand').hidden = !hand; if (hand) $('#dp-press-copy').value = hand; };
    const WAS = { approve: 'pressWasApproved', approve_later: 'pressWasApprovedLater', reject: 'pressWasRejected' }, SEND = { approve: 'pressSendYes', approve_later: 'pressSendLater', reject: 'pressSendNo' }, GONE = { approve: 'pressSentYes', approve_later: 'pressSentLater', reject: 'pressSentNo' };
    const last = () => { const l = sentHere(); return l.content === PRESS.content && WAS[l.what] ? T(WAS[l.what]) : ''; };
    const said = along => ({ sentence: PRESS[what], mark: PRESS.note, typed: what === 'reject' ? bfSend.clean(note.value).trim() : '', notes: along });
    /* one line on what the yes covers, and what stands against it on this page */
    const covers = () => {
      const no = what === 'reject', open = openQuestions(), not = ITEMS.filter(it => pickOf(it.id).value === 'not').length, go = unsent(no).length, own = no ? notes().length : 0;
      return [no ? T('pressRejects', { gate: PRESS.gate }) : N('pressCovers', PRESS.promises, { gate: PRESS.gate }), what === 'approve_later' ? T('pressLets') : !no && PRESS.approve_later ? D.yesStarts : '', !no && open ? N('pressOpen', open) : '', !no && not ? N('pressNot', not) : '', go ? N('pressAnswers', go) : '', own ? N('pressNotes', own) : '', no ? '' : T('pressRule')].filter(Boolean).join(' ');
    };
    const show = w => {
      what = w; first.hidden = !!w; ask.hidden = !w; if (!w) return;
      $('#dp-press-says').textContent = covers(); $('#dp-press-n').hidden = w !== 'reject';
      send.textContent = T(SEND[w]); state('');
      (w === 'reject' ? note : $('#dp-press-says')).focus();
    };
    async function go() {
      if (busy || !what) return;
      const w = what, along = w === 'reject' ? notes() : [], no = said(along), says = bfSend.noes(no, T), lines = unsent(w === 'reject'), before = lines.length ? bfSend.messages(lines, T) : [];
      busy = true; send.setAttribute('aria-disabled', 'true'); state(T('pressSending'));
      const { sent, code, sure } = await post.send(before.concat(says)), here = sent - before.length;
      if (sent >= before.length && lines.length) wentOut(lines);
      if (here > 0) keepSent({ content: PRESS.content, what: w });
      if (here === says.length) { wentOut([], along); show(''); state([T(GONE[w]), along.length ? N('pressNotesSent', along.length) : ''].filter(Boolean).join(' ')); first.querySelector('button').focus({ preventScroll: true }); }
      /* the text to copy holds all of the no, in one piece */
      else state([here > 0 ? T('pressSentSome', { i: here, n: says.length }) : T(sure ? 'pressFailed' : 'pressUnsure'), here < 1 && sent && before.length ? T('pressPart') : '', T('press_' + code)].filter(Boolean).join(' '), bfSend.noes(no, T, Infinity)[0]);
      busy = false; send.removeAttribute('aria-disabled');
    }
    /* a held key or a second click of a double click is no second press */
    const box = $('.d-press'); let at = 0;
    box.addEventListener('keydown', e => { if (e.repeat && e.target.closest('button')) e.preventDefault(); });
    box.addEventListener('click', e => {
      const b = e.target.closest('[data-press]'); if (!b) return;
      const k = b.dataset.press; if (k === 'send') { if (Date.now() - at > 500) go(); return; }
      if (busy) return;
      at = Date.now(); if (k === 'back') { show(''); state(last()); first.querySelector('button').focus(); } else show(k);
    });
    state(last());
  }

  /* ---------------------------------------------------------------- jumps */
  function goTo(dom) {
    const el = document.getElementById(dom); if (!el) return;
    const sec = el.closest('section.gr-sec');
    if (sec) { const f = $('.sx-fold', sec), body = $('.secbody', sec); if (f && body && body.hidden) { f.setAttribute('aria-expanded', 'true'); body.hidden = false; } }
    for (let d = el.parentElement; d; d = d.parentElement) if (d.tagName === 'DETAILS') d.open = true;
    /* a section whose items are all hidden comes with them: a heading alone tells nothing */
    const its = el.matches('section.gr-sec') ? $$('[data-item]', el) : [];
    if (its.length && its.every(r => r.hidden)) { off[el.id] = true; filter(); }
    if (el.dataset.item) { held.add(el.dataset.item); filter(); }
    else if (el.hidden && sec) { off[sec.id] = true; filter(); }
    /* a long jump lands at once: a glide over many screens helps nobody */
    const far = Math.abs(el.getBoundingClientRect().top) > 2 * innerHeight;
    el.scrollIntoView({ block: 'start', behavior: far || matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    el.classList.remove('d-flash'); void el.offsetWidth; el.classList.add('d-flash');
    try { if (location.hash !== '#' + dom) history.replaceState(null, '', '#' + dom); } catch (e) {}
    if (el.matches('section')) { const f = $('.sx-fold', el); if (f) f.focus({ preventScroll: true }); }
  }
  const route = () => { const h = location.hash.slice(1); if (h && document.getElementById(h)) goTo(h); };
  window.addEventListener('hashchange', route);

  /* ---------------------------------------------------------------- status line */
  const toast = $('#toast'); let tt = null;
  function say(text, label, act) {
    if (!toast || !text) return; toast.textContent = '';
    const s = document.createElement('span'); s.textContent = text; toast.appendChild(s);
    if (label) { const b = document.createElement('button'); b.type = 'button'; b.textContent = label; b.addEventListener('click', () => { toast.hidden = true; act(); }); toast.appendChild(b); }
    toast.hidden = false; clearTimeout(tt); tt = setTimeout(() => { toast.hidden = true; }, 6000);
  }

  /* ---------------------------------------------------------------- theme */
  const MOON = '<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M13.2 10.1A5.6 5.6 0 0 1 5.9 2.8a5.6 5.6 0 1 0 7.3 7.3Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>';
  const SUN = '<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="3" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M3.4 12.6l1.1-1.1M11.5 4.5l1.1-1.1" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';
  const tb = $('#themebtn');
  const themeNow = () => document.documentElement.dataset.theme || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  function showTheme() { const dark = themeNow() === 'dark', w = dark ? T('lightMode') : T('darkMode'); $('.th-icon', tb).innerHTML = dark ? SUN : MOON; $('.th-word', tb).textContent = w; if (w) tb.setAttribute('aria-label', w); tb.setAttribute('aria-pressed', String(dark)); }
  const applyTheme = t => { if (t) document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme; showTheme(); };
  const forced = new URLSearchParams(location.search).get('theme');
  try { applyTheme(forced || localStorage.getItem(KEY + '-theme') || ''); } catch (e) { applyTheme(forced || ''); }
  tb.addEventListener('click', () => { const t = themeNow() === 'dark' ? 'light' : 'dark'; applyTheme(t); try { localStorage.setItem(KEY + '-theme', t); } catch (e) {} });

  /* ---------------------------------------------------------------- start */
  head(); changes(); sections(); document.querySelectorAll('[data-item]').forEach(r => { const it = BY[r.dataset.item]; if (it) clock(it, r); }); tips($('#app'));
  rows = $$('[data-item]'); rows.forEach(wire); if (PRESS) wirePress();
  store.unsent(); view.unsent(); paint(); route();
  store.start(); view.start();
  window.__dp = { marks: M, unsent: store.dirty, state: stateOf, mode: () => store.state().mode + (store.state().synced ? ' synced' : '') };
  window.__ready = true;
}
