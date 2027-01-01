/* The kit of an article: behaviour for a page that a session writes itself. It has no layout. An article may carry all of
   these marks, some or none, and what it does not carry is not there. article.py puts the kit in and checks the ids.

   On what the article says
     data-point="reminders"     one thought that is read and marked alone. The id stays when the text changes
     data-title="..."           on a point: its name in lists, else its first heading or its first words
     data-promise="P-1 P-2"     this rests on these: a button opens their exact words. On a <button>, that button does
     data-item="D-4"            on an empty element: the entry of the data file stands here, in the open. Where the sentence of the point tells it already, name it
                                with data-promise, and it opens with the exact words
     data-question="Q-3"        a question stands here. data-answer="picked" says that an answer is chosen and not sent, "sent" that it is given.
                                The page sets it, also later by script, and the kit does for a question that is answered here. Without it the question is open
     data-part="Prices"         a part of the page with its name. It always stays: where points of it are hidden, a quiet line says how many and shows them
     <ins>, <del>               new and gone since the last yes. data-was="a week" on an element writes both: what it said before, and that it is new.
                                When article.py knows the page of the last yes, the kit writes them itself where the article has none. Without one it writes
                                them against what the reader last looked at, in each point where the article has none. There is no other mark of a change
     data-live                  on an element that a script of the page writes into: its words are not compared with those of an earlier visit
     <a href="#id" data-marks>  gets what waits behind it: unread, changed, waiting for an answer. aria-current stands on the one being read
   Where something of the kit stands, each on an empty element, anywhere, as often as wanted
     data-kit="bar"             all of the next eight in one bar that stays in sight, and Done where questions are answered. How many read points are hidden,
                                Show all and the way to take a read mark back always stand in it. Without a bar these three stand at the lower edge of the screen
     data-kit="progress" "next" "unread" "changes" "parts" "back" "undo" "saved"
     data-kit="news"            what changed since the last yes, or before there is one since the reader last looked, with links, and what is gone. Without it a
                                line below the first heading names the points that are gone since the last yes
     data-kit="key"             one line: what the marks of a change look like
     data-kit="everything"      a fold with all that the data file holds, word for word
     data-kit="example"         with data-file="try.html" and a title: that page to try, in a frame that cannot reach this one
   On the page of a final gate, also on empty elements. final.py says what stands there and what has to be on the page
     data-kit="cautions"        the lines of the top of the engine's own page and each promise that did not pass, in the open
     data-kit="promises"        a fold with all promises, each with what was seen when it was checked
     data-kit="edits"           with data-design="https://...": the link to the article of the design, and one fold with the changed words of every edit
     data-kit="checks"          each check with what it proves and its result
   Answering, also on empty elements, in a page that has no script of its own. answers.js does it, as on a question page
     data-kit="answer"          on the element with data-question or inside it: the question in the words of the data file, its options, Other and a text
     data-kit="done"            Done, which sends the answers to Claude, and what became of them
   The answer to the gate, on an empty element, once and in a page that has no script of its own
     data-kit="gate"            Approve and Reject, with sentences that article.py wrote for this very page
     data-kit="report"          a fold with what a reader found who did not write the page, as plain text
   Inside a point data-kit="state", "read" and "note" place these three. A point with none of them gets one row at its end: its state, Read, Note and Exact
   words, one button for all that the point rests on. A point takes the attribute data-only-read when it wants no note.
   The page opens with only what is unread or changed. A point that stands as it was at the last yes counts as seen, and no read mark is written for it. A point with an unfinished note, an open question or an entry that waits for an answer is never hidden, nor
   is one that holds the buttons of the gate, Done, everything or cautions. data-unread-only="off" on any element of the kit: the page opens with all of it. What the reader
   chose last is kept and comes before that.

   To restyle: everything of the kit stands in the layer "bf-kit", so any rule of the page wins. A point has data-state="unread", "changed" or "read",
   the page has data-changes="on" or "off", and the parts have the classes of kit.css. Words: see kit.json and article.py.
   For a script of the page: bfKit.go(id or element) leads there and opens what hides it, bfKit.state(id) gives the state, and the document
   gets the event "bf-kit" after each change.

   Stored in the database of the page, one document for each point: "marks" (read, read_h, read_text, note, note_done, note_sent and their times) and "opened"
   (the words of the version that was opened last and of the one before). "picks" holds one document for each question that is answered here, and "view" what the reader chose to see. A point that changed is unread again. Before there
   is a yes, what changed is marked against the words the reader last marked as read, else against the version they opened before this one. */
{
  /* The data is the script right before this one, where article.py put it. Looked up by its id, an element of the page could stand for it. */
  const isScript = e => e instanceof HTMLScriptElement || e instanceof SVGScriptElement, me = Object.getOwnPropertyDescriptor(Document.prototype, 'currentScript').get.call(document), given = isScript(me) ? me.previousElementSibling : null;
  if (!isScript(given) || given.id !== 'kit-data') throw new Error('the kit has no data');
  const D = JSON.parse(given.textContent), W = D.words, ROOT = document.documentElement;
  const $$ = (s, r) => [...(r || document).querySelectorAll(s)];
  const T = (k, v) => Object.keys(v || {}).reduce((s, n) => s.split('{' + n + '}').join(String(v[n])), W[k] || '');
  const N = (k, n) => T(n === 1 && W[k + 'One'] ? k + 'One' : k, { n });
  /* text goes in as text, never as HTML. What stands in data-bf is the kit's and no word of the article */
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids.filter(k => k)); return e; };
  const own = (tag, cls, ...kids) => { const e = el(tag, cls, ...kids); e.dataset.bf = ''; return e; };
  const button = (text, act, cls) => { const b = own('button', 'bf-btn' + (cls ? ' ' + cls : ''), text); b.type = 'button'; b.addEventListener('click', act); return b; };
  const say = (e, text) => { if (e.textContent !== text) e.textContent = text; };
  const show = (e, on) => { if (e.hidden === !!on) e.hidden = !on; };
  const clip = s => s.length > 70 ? s.slice(0, 67).replace(/\s+\S*$/, '') + '...' : s;
  const now = () => new Date().toISOString();

  /* what differs from the article that the last yes was given on, as article.py found it. Without one nothing does */
  const Y = Object.assign({ new: [], gone: [], points: {}, entries: {}, marks: {}, had: {}, fixes: [], corrected: [] }, D.yes); ['points', 'entries', 'marks', 'had'].forEach(k => { Y[k] = Object.assign(Object.create(null), Y[k]); });
  /* the word of a mark, for who cannot see its look */
  const spoken = k => own('span', 'bf-sr', ' ' + T(k) + ' ');

  /* ---------------------------------------------------------------- the entries of the data file, by id */
  const ITEMS = Object.create(null);
  D.sections.forEach(s => s.groups.forEach(g => g.items.forEach(it => { ITEMS[it.id] = it; })));
  const rich = s => { const p = String(s).split('`'); if (p.length % 2 === 0) { const t = p.pop(); p[p.length - 1] += '`' + t; } return p.map((x, i) => i % 2 ? el('code', '', x) : x); };
  const paras = s => String(s).split('\n').filter(x => x.trim()).map(x => el('p', '', ...rich(x.trim())));
  const label = k => T(k) && el('p', 'bf-lbl', T(k));
  /* the lines that a fold of an old text shows: `1, 4-6`, and all for no numbers */
  const lines = s => { if (!s) return null; const o = new Set(); s.split(',').forEach(x => { const [a, b] = x.split('-').map(Number); for (let n = a; n <= (b || a); n++) o.add(n); }); return o; };
  function held(f) {
    if (f.text !== undefined) return paras(f.text);
    const marks = lines(f.marks), shown = lines(f.shown);
    return (D.texts[f.of] || []).map((l, i) => !shown || shown.has(i + 1) ? el('p', '', marks && !marks.has(i + 1) && T('entryBeside') + ': ', ...rich(l)) : null).filter(Boolean);
  }
  /* filled when it is first opened, and never a part of the words that are compared */
  const late = (name, fill, cls) => { const d = el('details', cls || '', el('summary', '', name)); d.dataset.live = ''; d.addEventListener('toggle', () => { if (d.open && !d.dataset.full) { d.dataset.full = '1'; d.append(...fill()); } }); return d; };
  /* One entry as it stands in the data file, and nothing in it is read as markup. `marks`: its first text is marked against the last yes. `all`: with the
     session that wrote it, which says nothing about the design and stands only in the fold with everything. */
  function entry(id, { marks = true, all = false } = {}) {
    const it = ITEMS[id]; if (!it) return own('p', 'bf-entry', T('wordsNone', { id }));
    const said = el('div', 'bf-entry-text', ...paras(it.text)), e = own('div', 'bf-entry', named(id), said);
    if (marks && id in Y.entries) against(said, Y.entries[id]);
    rest(all ? it : { ...it, facts: (it.facts || []).filter(f => it.approve || f.k !== 'who' || !/\bsession \S/.test(f.value)) }, e);
    return e;
  }
  const named = id => el('p', 'bf-id-line', (ITEMS[id] ? ITEMS[id].kind.charAt(0).toUpperCase() + ITEMS[id].kind.slice(1) + ' ' : '') + id);
  const bare = s => String(s).split('`').join(''), flat = s => cut(s).map(x => x.w).join(' ');
  function against(said, was) {
    const told = [];
    if (flat(bare(was)) === flat(words(said).text)) told.push(el('p', 'bf-told', T('entryDetails'))); else colour(said, bare(was), n => told.push(n));
    said.append(...told);
  }
  /* all of an entry but its first text */
  function rest(it, e) {
    (it.facts || []).forEach(f => e.append(el('p', '', el('span', 'bf-lbl', f.label + ': '), ...rich(f.value))));
    if (it.quote) e.append(label('entryQuote') || '', el('blockquote', '', ...paras(it.quote)));
    if (it.problem) e.append(label('entryProblem') || '', ...paras(it.problem));
    if (it.options) e.append(label('entryOptions') || '', ...it.options.map(o => el('p', '', o.key + ') ', ...rich(o.text), o.pick && T('entryProposed') && el('span', 'bf-tag', T('entryProposed')))));
    ['state', 'undo'].forEach(k => { if (it[k]) e.append(label('entry' + k.charAt(0).toUpperCase() + k.slice(1)) || '', ...paras(it[k])); });
    (it.code || []).forEach(c => { const p = el('pre', '', el('code', '', c)); p.tabIndex = 0; e.append(p); });
    (it.pictures || []).forEach(p => { if (!/^data:image\/(png|jpeg|gif|webp|svg\+xml);/.test(p.src || '')) return; const i = el('img'); i.alt = p.alt || ''; i.src = p.src; e.append(i, p.alt ? el('p', '', p.alt) : ''); });
    if (it.more) e.append(...paras(it.more));
    (it.links || []).forEach(l => { if (!/^https:\/\//.test(l.href || '')) return; const a = el('a', '', l.label || l.href); a.href = l.href; a.target = '_blank'; a.rel = 'noopener noreferrer'; e.append(el('p', '', a)); });
    (it.folds || []).forEach(f => f.open ? e.append(f.name ? el('p', 'bf-lbl', f.name) : '', ...held(f)) : e.append(late(f.name, () => held(f))));
    return e;
  }

  /* ---------------------------------------------------------------- the words of an element, and where each stands
     The same words as article.py takes: no word that is gone (<del>), and a space between the words of two blocks. */
  const BLOCKS = new Set('address article aside blockquote br caption dd details dialog div dl dt figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol option p pre section summary table tbody td text tfoot th thead tr ul'.split(' '));
  const PASS = 'script, style, template, noscript, textarea, input, select, del, [data-live], #bf-tip';
  /* a word is one piece, and so are an id such as P-12 and each sign beside them */
  const cut = s => Array.from(s.matchAll(/(?<![\p{L}\p{N}_-])[A-Z]{1,4}-\d+(?:\.\d+)*(?![\p{L}\p{N}_])|[\p{L}\p{M}\p{N}_]+|[^\s\p{L}\p{M}\p{N}_]/gu), m => ({ w: m[0], at: m.index, end: m.index + m[0].length }));
  function words(root) {
    const spots = [], fresh = []; let s = '';
    (function walk(n) {
      n.childNodes.forEach(k => {
        if (k.nodeType === 3) { spots.push({ node: k, at: s.length }); s += k.nodeValue; return; }
        if (k.nodeType !== 1 || k.matches(PASS) || (k.dataset && 'bf' in k.dataset)) return;
        const gap = BLOCKS.has(k.localName), at = s.length; if (gap) s += ' '; walk(k); if (gap) s += ' ';
        if (k.localName === 'ins') fresh.push({ at, end: s.length });
      });
    })(root);
    return { list: cut(s), spots, fresh, text: s.split(/\s+/).filter(Boolean).join(' ') };
  }
  /* The runs in which two lists of words differ: [from, to) of the new list, and [old, end) of the earlier one. Null when more than half is new,
     unless `any` is set. */
  function differ(was, is, any) {
    let a = 0, z = 0; while (a < was.length && a < is.length && was[a] === is[a]) a++;
    while (z < was.length - a && z < is.length - a && was[was.length - 1 - z] === is[is.length - 1 - z]) z++;
    const x = was.slice(a, was.length - z), y = is.slice(a, is.length - z), w = y.length + 1, most = Math.max(was.length, is.length);
    if (x.length * y.length > 1.6e7) return null;
    const t = new Uint16Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) t[i * w + j] = x[i] === y[j] ? t[(i + 1) * w + j + 1] + 1 : Math.max(t[(i + 1) * w + j], t[i * w + j + 1]);
    if (!any && (a + z + t[0]) * 2 < most) return null;
    const runs = []; let i = 0, j = 0, cur = null;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) { cur = null; i++; j++; continue; }
      if (!cur) { cur = { from: a + j, to: a + j, old: a + i, end: a + i }; runs.push(cur); }
      if (j < y.length && (i === x.length || t[i * w + j + 1] >= t[(i + 1) * w + j])) { j++; cur.to = a + j; } else { i++; cur.end = a + i; }
    }
    return runs;
  }
  /* Changes that are parted by one or two equal words read as one change. */
  const ISLAND = 3, size = r => Math.max(r.to - r.from, r.end - r.old);
  const calm = runs => runs.reduce((l, r) => { const x = l[l.length - 1]; if (x && r.from - x.to < ISLAND && Math.min(size(x), size(r)) >= ISLAND) { x.to = r.to; x.end = r.end; } else l.push({ ...r }); return l; }, []);
  /* The two marks. There is one kind of them: against the last yes, and before there is one against what the reader last looked at. */
  const gone = t => el('del', 'bf-auto', spoken('markGone'), t), fresh = t => el('ins', 'bf-auto', spoken('markNew'), t);
  const before = was => own('details', 'bf-before', el('summary', '', T('before')), el('p', '', was));
  const LETTER = /[\p{L}\p{N}]/u;
  const holds = (l, part) => (' ' + l.join(' ') + ' ').includes(' ' + part.join(' ') + ' ');
  /* The words of an element as its own marks say that they stood before: with what is struck out and without what is marked as new. Where these are the
     earlier words, the marks of the article tell all of the change, and where they differ, they do not. A mark can end inside a word or between two words
     with no blank, so both readings are tried. */
  function beforeMarks(root, then) {
    const was = then.map(x => x.w), read = apart => {
      const spots = [], fresh = []; let s = '';
      (function walk(n, del) {
        n.childNodes.forEach(k => {
          if (k.nodeType === 3) { spots.push({ node: k, at: s.length, del }); s += k.nodeValue; return; }
          const out = k.nodeType === 1 && k.localName === 'del'; if (k.nodeType !== 1 || (k.dataset && 'bf' in k.dataset) || (!out && k.matches(PASS))) return;
          if (k.localName === 'ins') { fresh.push({ at: s.length, words: words(k).list.map(x => x.w) }); if (apart) s += ' '; return; }
          const gap = BLOCKS.has(k.localName) || (out && apart); if (gap) s += ' '; walk(k, del || (out ? k : null)); if (gap) s += ' ';
        });
      })(root, null);
      const list = cut(s), runs = differ(was, list.map(x => x.w)); list.forEach(x => { x.del = spots.some(p => p.del && p.at <= x.at && p.at + p.node.length >= x.end); });
      return { list, spots, fresh, runs, far: runs ? runs.reduce((n, r) => n + r.to - r.from + r.end - r.old, 0) : Infinity };
    };
    const a = read(false); if (!a.far) return a;
    const b = read(true); return b.far < a.far ? b : a;
  }
  /* Whether new words that the article marks beside this place hold the run: then it stands there still. What is struck out between the two does not part them. */
  const stands = (r, then, now) => { const run = then.slice(r.old, r.end).map(x => x.w); return now.fresh.some(f => { const n = now.list.filter(x => x.end <= f.at).length, between = n < r.from ? now.list.slice(n, r.from) : now.list.slice(r.to, n); return between.every(x => x.del) && holds(f.words, run); }); };
  /* Marks what differs from the words that stood there. The words stay in their elements, each run is only wrapped. What is mostly new stays plain, with its earlier words in a fold. */
  function colour(root, was, put) {
    const then = cut(was), now = beforeMarks(root, then), hand = !!root.querySelector('ins, del'), runs = now.runs && !hand ? calm(now.runs) : now.runs;
    if (!runs || (!hand && runs.reduce((n, r) => n + r.to - r.from, 0) * 2 > now.list.length)) { put(before(was)); return; }
    const edits = []; let unseen = false;
    runs.forEach(r => {
      const at = now.list[r.from], end = now.list[r.from - 1];
      if (r.end > r.old && !stands(r, then, now)) edits.push({ at: at ? at.at : end ? end.end : 0, gone: was.slice(then[r.old].at, then[r.end - 1].end) });
      if (r.to > r.from) edits.push({ at: at.at, end: now.list[r.to - 1].end });
    });
    now.spots.slice().reverse().forEach(({ node, at, del }) => {
      const stop = at + node.length, drawn = !node.parentElement || node.parentElement.closest('svg');
      edits.slice().reverse().forEach(e => {
        if (e.gone !== undefined) {
          if (e.done || drawn || e.at < at || e.at > stop) return;
          e.done = true; if (del) del.before(gone(e.gone)); else node.splitText(e.at - at).before(gone(e.gone)); return;
        }
        const from = Math.max(e.at, at), to = Math.min(e.end, stop, at + node.length); if (from >= to || !node.nodeValue.slice(from - at, to - at).trim()) return;
        if (drawn) { unseen = true; return; }
        if (del || node.parentElement.closest('ins')) return;
        const mid = node.splitText(from - at); mid.splitText(to - from); const s = fresh(''); mid.replaceWith(s); s.append(mid);
      });
    });
    /* in a drawing no mark can stand, so a line says it */
    if (unseen || edits.some(e => e.gone !== undefined && !e.done)) put(own('p', 'bf-told', T('pointChanged')));
  }
  /* The changed words of an entry and a few beside them, as one line, and how many words that is. Null when nobody knows what it said before. */
  const AROUND = 9;
  function brief(id, was) {
    const now = bare(ITEMS[id].text); if (!was) return null; was = bare(was);
    if (flat(was) === flat(now)) return { n: 0, kids: [el('p', '', T('entryDetails'))] };
    const a = cut(was), b = cut(now), got = differ(a.map(x => x.w), b.map(x => x.w)), runs = got && calm(got);
    if (!runs) return { n: b.length, kids: [el('p', '', now), before(was)] };
    const p = el('p'), put = (...k) => p.append(...k); let at = 0, n = 0;
    const same = (to, last) => {
      const from = at ? b[at - 1].end : 0, end = last ? now.length : b[to] ? b[to].at : now.length, right = last ? 0 : AROUND; n += Math.min(to - at, AROUND + right);
      if (to - at <= AROUND + right + 1) put(now.slice(from, end)); else put(now.slice(from, b[at + AROUND - 1].end), ' \u2026 ', right ? now.slice(b[to - right].at, end) : '');
    };
    runs.forEach(r => {
      same(r.from, false); n += size(r);
      if (r.end > r.old) put(gone(was.slice(a[r.old].at, a[r.end - 1].end)));
      if (r.to > r.from) put(fresh(now.slice(b[r.from].at, b[r.to - 1].end)));
      at = r.to;
    });
    if (at < b.length) same(b.length, true);
    return { n, kids: [p] };
  }
  /* the entries that a point was tied to when the reader last looked, by id, or null when nobody knows */
  const lastOf = l => { try { const o = l && JSON.parse(l.of); return o && typeof o === 'object' ? Object.assign(Object.create(null), o) : null; } catch (e) { return null; } };
  const MARKS = 'ins, del, .bf-told, .bf-before';
  /* takes back what the kit marked itself */
  function plain(root) {
    /* not in an entry that is marked against the yes: those marks stay */
    const mine = q => $$(q, root).filter(e => { const x = e.closest('[data-entry]'); return !x || !(x.dataset.entry in Y.entries); });
    mine('del.bf-auto, .bf-told, .bf-before, ins.bf-auto > .bf-sr').forEach(e => e.remove());
    mine('ins.bf-auto').forEach(e => e.replaceWith(...e.childNodes)); root.normalize();
  }

  /* ---------------------------------------------------------------- the points, and what the reader left on them */
  const P = Object.create(null), IDS = [];
  $$('[data-was]').forEach(e => { const i = el('ins', '', ...e.childNodes); e.append(el('del', '', e.dataset.was), ' ', i); });
  /* A mark that stood on the article of the last yes already is none since then, and one around whole points gives way to what is known of each. */
  const unmark = e => { const s = e.localName === 'del' ? '' : el('span'); if (s) { [...e.attributes].forEach(a => s.setAttribute(a.name, a.value)); s.append(...e.childNodes); } e.replaceWith(s); };
  if (D.yes) {
    $$('ins').filter(e => $$('[data-point]', e).some(x => x.dataset.point in D.points && !Y.new.includes(x.dataset.point))).forEach(unmark);
    Object.keys(Y.marks).forEach(id => {
      const e = $$('[data-point]').find(x => x.dataset.point === id), old = Y.marks[id].map(([k, t]) => k + ' ' + flat(t)); if (!e) return;
      [e, ...$$('ins, del', e)].filter(x => x.matches('ins, del') && old.includes(x.localName + ' ' + flat(words(x).text))).forEach(unmark);
    });
  }
  /* a point that is new as a whole stands plain: its state says that it is new */
  Y.new.forEach(id => {
    const e = $$('[data-point]').find(x => x.dataset.point === id); if (!e) return;
    const w = words(e), around = e.closest('ins'); if (around) { if ($$('[data-point]', around).every(x => Y.new.includes(x.dataset.point))) unmark(around); return; }
    if (w.fresh.length && w.list.every(x => !LETTER.test(x.w) || w.fresh.some(f => f.at <= x.at && f.end >= x.end))) $$('ins', e).forEach(unmark);
  });
  const byHand = new Set($$('[data-point]').filter(e => e.closest('ins') || e.querySelector('ins, del')).map(e => e.dataset.point));
  $$('ins').forEach(e => e.prepend(spoken('markNew'))); $$('del').forEach(e => e.prepend(spoken('markGone')));
  $$('[data-item]').forEach(e => e.dataset.item.split(/\s+/).filter(Boolean).forEach(id => { const x = entry(id); x.dataset.entry = id; e.append(x); }));
  $$('[data-point]').forEach(e => {
    const id = e.dataset.point; if (P[id] || !(id in D.points)) return;
    const ties = ['promise', 'question', 'item'].flatMap(k => [e, ...$$('[data-' + k + ']', e)].flatMap(x => (x.dataset[k] || '').split(/\s+/))).filter(x => ITEMS[x]);
    const head = e.querySelector('h1, h2, h3, h4, h5, h6'), text = words(e).text;
    if (!e.id && !document.getElementById(id)) e.id = id;
    P[id] = { id, el: e, h: D.points[id], ties: [...new Set(ties)], text, shut: [], below: [], title: e.dataset.title || clip(head && words(head).text || text) || id }; IDS.push(id);
  });
  /* Something about a point that is no word of it stands above its row, else at its end, or right after it where nothing may stand inside. */
  const atEnd = (p, n) => { if (p.el.matches('tr') && p.el.cells.length) p.el.cells[p.el.cells.length - 1].append(n); else if (p.el.matches('p, h1, h2, h3, h4, h5, h6, table, ul, ol, dl')) p.el.after(n); else p.el.append(n); };
  function below(p, n) { p.below.push(n); if (p.acts) p.acts.before(n); else atEnd(p, n); }
  /* What differs in a point, as { text, came, went, moved, drawn, was }: its words before, when they were others, the entries that it newly rests on, those that it
     no longer does with what they said, those that say something else now, whether something without words changed, and what each entry said. */
  const sinceYes = p => { const y = Y.points[p.id]; return y ? { came: [], went: [], moved: [], ...y, was: Y.entries } : null; };
  function sinceLook(p, l) {
    const had = lastOf(l), was = Object.create(null), d = { text: !l.text || l.text === p.text ? undefined : l.text, came: [], went: [], moved: [], was };
    if (had) {
      Object.keys(had).forEach(i => { if (had[i] && typeof had[i].s === 'string') was[i] = had[i].s; });
      d.came = p.ties.filter(i => !had[i]); d.moved = p.ties.filter(i => had[i] && had[i].h !== ITEMS[i].h); d.went = Object.keys(had).filter(i => !p.ties.includes(i)).map(i => [i, was[i] || '']);
    }
    d.drawn = d.text === undefined && !d.came.length && !d.moved.length && !d.went.length;
    return d;
  }
  /* Words up to which the changed exact words stand in the open, under a sentence that stayed. */
  const SHORT = 45;
  /* A point that is new since the yes has nothing there to be compared with. Once the reader has read it, a later change is marked against that. */
  const byLook = id => !D.yes || Y.new.includes(id);
  function explain(p, d) {
    const open = $$('[data-entry]', p.el), shown = i => open.some(x => x.dataset.entry === i), put = n => below(p, n);
    if (d.text !== undefined) colour(p.el, d.text, put);
    if (byLook(p.id)) open.forEach(x => { const i = x.dataset.entry; if (d.moved.includes(i) && d.was[i] && !(i in Y.entries)) against(x.querySelector('.bf-entry-text'), d.was[i]); });
    if (d.drawn) put(own('p', 'bf-told', T('pointChanged')));
    /* an entry that the point shows in the open is marked there. `near`: a button of the point opens its exact words. `fix`: the judge called its edit one */
    const opened = new Set([p.el, ...$$('[data-promise]', p.el)].filter(e => !e.closest('del')).flatMap(e => (e.dataset.promise || '').split(/\s+/))), row = () => !byLook(p.id) || [p.el, ...$$('[data-promise]', p.el)].some(x => x.dataset.promise && !x.matches('button'));
    const bits = [...d.moved.filter(i => !shown(i)).map(i => ({ ...brief(i, d.was[i]), near: opened.has(i), fix: Y.fixes.includes(i) })),
      ...d.came.filter(i => !shown(i) && !d.moved.includes(i)).map(i => ({ n: cut(ITEMS[i].text).length, kids: [el('p', '', fresh(bare(ITEMS[i].text)))], near: opened.has(i) })),
      ...d.went.map(([, t]) => ({ ...(t && { n: cut(t).length, kids: [el('p', '', gone(bare(t)))] }), near: row() }))];
    const line = (k, l = []) => put(own('div', 'bf-told', el('p', '', T(k)), ...l.flatMap(b => b.kids))), known = bits.filter(b => b.kids), far = known.filter(b => !b.near);
    if (d.text === undefined) {
      if (!bits.length) return;
      const near = known.some(b => b.near), lost = known.length < bits.length;
      if (!lost && (!near || known.reduce((n, b) => n + b.n, 0) <= SHORT)) line('sameSentence', known);
      else { line(near ? 'sameSentenceLong' : 'sameSentenceLost'); if (far.length) line('alsoRests', far); }
      return;
    }
    /* another sentence of the point changed, and that alone would leave these unsaid */
    const also = bits.filter(b => !b.fix && (b.near || !b.kids)); if (also.length) line(also.some(b => b.kids) ? 'alsoWords' : 'alsoLost');
    const rests = far.filter(b => !b.fix); if (rests.length) line('alsoRests', rests);
  }
  const texts = p => { const o = {}; p.ties.forEach(i => { o[i] = { h: ITEMS[i].h, s: ITEMS[i].text }; }); return JSON.stringify(o); };
  const saw = p => ({ h: p.h, text: p.text, of: texts(p) });

  /* What the store holds is data from outside: only known fields of the known kinds are taken. */
  const taken = (texts, flags) => v => { const o = {}; if (v && typeof v === 'object') { texts.forEach(k => { if (typeof v[k] === 'string') o[k] = v[k]; }); flags.forEach(k => { if (typeof v[k] === 'boolean') o[k] = v[k]; }); } return o; };
  const READ = ['read_h', 'read_text', 'read_of', 'was_h', 'was_text', 'was_of', 'read_at'], NOTE = ['note', 'note_h', 'note_sent', 'note_at'], SEEN = ['h', 'text', 'of', 'was_h', 'was_text', 'was_of', 'title', 'build', 'was_build', 'seen_at'];
  const drawn = Object.create(null); let ready = false; const known = id => id in P;
  const marks = bfStore({ key: 'bf-article-' + D.key, name: 'marks', known, clean: taken(READ.concat(NOTE, 'title'), ['read', 'note_done']), kinds: { read: ['read', ...READ], note: ['note_done', ...NOTE] }, paint: () => ready && paint(), status: () => ready && status() });
  const opened = bfStore({ key: 'bf-article-' + D.key + '-opened', name: 'opened', known, clean: taken(SEEN, ['fresh']), kinds: { seen: ['fresh', ...SEEN] }, paint: () => ready && visit(), status: () => ready && status() });
  /* What the reader chose to see is kept for them on this page, one document for all of it. */
  const ALL = 'shown', view = bfStore({ key: 'bf-article-' + D.key + '-view', name: 'view', known: id => id === ALL, clean: taken(['all_at'], ['all']), kinds: { all: ['all', 'all_at'] }, paint: () => ready && paint(), status: () => ready && status() });
  const settled = s => s.synced || s.mode === 'local';

  /* Once for each version: what the point said in the version opened before this one goes to was_*, and what it says now takes its place. */
  let visited = false;
  function visit() {
    if (!visited && settled(opened.state())) {
      visited = true;
      const before = IDS.map(id => opened.M[id]).concat(Object.values(opened.rest)).filter(o => o && o.build && o.build !== D.build).sort((a, b) => a.seen_at < b.seen_at ? 1 : -1)[0];
      IDS.forEach(id => {
        const p = P[id], o = opened.M[id]; if (o && o.build === D.build) return;
        const s = saw(p), w = o && o.h ? { was_h: o.h, was_text: o.text || '', was_of: o.of || '' } : { was_h: '', was_text: '', was_of: '' };
        opened.change(id, Object.assign(s, w, { title: p.title, build: D.build, was_build: before ? before.build : '', fresh: !o && !!before, seen_at: now() }));
      });
    }
    paint();
  }
  /* The words the reader last looked at: those they marked as read, before a mark that they took back, or else the version opened before this one. */
  function last(id) {
    const m = marks.M[id] || {}, o = opened.M[id] || {}, pick = (x, k) => x[k + '_h'] ? { h: x[k + '_h'], text: x[k + '_text'] || '', of: x[k + '_of'] || '' } : null;
    return m.read === true ? pick(m, 'read') : m.read === false ? pick(m, 'was') || pick(m, 'read') : o.build === D.build ? pick(o, 'was') : null;
  }
  /* What stands as it was at the last yes counts as seen. That is a rule of showing: no read mark is written. */
  const approved = id => !!D.yes && !Y.new.includes(id) && !(id in Y.points) && !byHand.has(id);
  const marked = id => { const m = marks.M[id] || {}; return m.read === true && m.read_h === P[id].h; };
  const differs = id => { const m = marks.M[id] || {}, l = last(id); return m.read === true || (D.yes ? !Y.new.includes(id) : !!l && l.h !== P[id].h); };
  const stateOf = id => marked(id) || approved(id) ? 'read' : differs(id) ? 'changed' : 'unread';
  /* "again" when what the reader marked as read was a change already */
  const again = id => { const m = marks.M[id] || {}; return m.read === true && (D.yes ? m.read_h !== Y.had[id] : !!m.was_h); };
  const saysState = id => ({ read: () => marked(id) ? (P[id].reads.length ? '' : T('stateRead')) : T(Y.corrected.includes(id) ? 'stateCorrected' : 'stateApproved'), changed: () => T(again(id) ? 'stateAgain' : 'stateChanged'), unread: () => T(Y.new.includes(id) ? 'stateNew' : 'stateUnread') })[stateOf(id)]();
  function setRead(id, on) {
    const p = P[id], s = saw(p), l = last(id), w = l && l.h !== p.h ? l : { h: '', text: '', of: '' };
    marks.change(id, on ? { read: true, read_h: s.h, read_text: s.text, read_of: s.of, was_h: w.h, was_text: w.text, was_of: w.of, title: p.title, read_at: now() } : { read: false, read_at: now() });
  }
  /* the notes that no Reject took along yet, and what is kept once one did */
  const unsentNotes = () => IDS.filter(id => noteOf(id).trim() && marks.M[id].note_sent !== noteOf(id).trim()).map(id => ({ id, title: P[id].title, text: noteOf(id).trim(), old: !!marks.M[id].note_h && marks.M[id].note_h !== P[id].h }));
  function notesSent(l) {
    l.filter(({ id, text }) => noteOf(id).trim() === text).forEach(({ id, text }) => { writing.delete(id); marks.change(id, { note: noteOf(id), note_h: marks.M[id].note_h || P[id].h, note_done: true, note_sent: text, title: P[id].title, note_at: now() }); });
    paint();
  }
  const noteOf = id => (marks.M[id] || {}).note || '', unfinished = id => !!noteOf(id).trim() && marks.M[id].note_done !== true;

  /* ---------------------------------------------------------------- what is shown */
  let undo = '';
  /* until it is known what the reader chose last, nothing leaves the page */
  const byItself = !document.querySelector('[data-kit][data-unread-only="off"]'), chosen = () => (view.M[ALL] || {}).all;
  const only = () => typeof chosen() === 'boolean' ? !chosen() : byItself && (settled(view.state()) || view.state().late);
  const seeAll = all => { stay.clear(); GAPS.forEach(g => { g.open = false; }); view.change(ALL, { all, all_at: now() }); paint(); };
  const stay = new Set(), writing = new Set();
  /* an answer that is being typed does not leave the page under the reader */
  const typing = id => { const a = document.activeElement; return !!a && a.matches('.bf-answer textarea') && P[id].el.contains(a); };
  /* What waits for the reader in a point: a question of it that is not answered, also one that only its entry shows and that the page asks nowhere else, an entry
     that needs an answer of its own (the part "waits: you"), and what the page ends with. */
  const ENDS = '[data-kit="gate"], [data-kit="done"], [data-kit="everything"], [data-kit="cautions"], [data-kit="bar"]';
  const stand = id => (D.stands || {})[id] || {}, forYou = id => (ITEMS[id].facts || []).some(f => f.k === 'waits' && /^you$/i.test(f.value));
  const waiting = id => openQs().some(q => P[id].el.contains(q.el)) || P[id].ties.some(i => forYou(i) || (stand(i).open && !ASKED.has(i))) || holdsEnd(P[id].el);
  const holdsEnd = e => e.matches(ENDS) || !!e.querySelector(ENDS);
  const canHide = id => only() && stateOf(id) === 'read' && !stay.has(id) && !unfinished(id) && !writing.has(id) && !typing(id) && !waiting(id);
  const hides = id => canHide(id) && !GAPS.some(g => g.open && g.ids.includes(id));
  const parts = $$('[data-part]').map((e, i) => { if (!e.id) e.id = 'part-' + (i + 1); return { el: e, ids: IDS.filter(id => e.contains(P[id].el)) }; });
  /* Where points are hidden a quiet line says how many, and one press shows them there, so that the whole design stays in sight. One line for each part, and
     outside of the parts for each heading. It stands before the first point, and never in a table, a list or a line. */
  const GAPS = [], HEADS = $$('h1, h2, h3, h4').filter(h => !h.closest('[data-point], [data-part], [data-bf], table'));
  IDS.forEach(id => {
    const e = P[id].el, part = e.parentElement.closest('[data-part]'), key = part || HEADS.filter(h => h.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING).pop() || null, g = GAPS.find(x => x.key === key);
    if (g) { g.ids.push(id); return; }
    let up = e; for (let x = e.parentElement; x && x !== document.body; x = x.parentElement) if (x.matches('table, ul, ol, dl, p')) up = x;
    const n = { key, ids: [id], open: false, said: own('span'), line: null }; n.act = button('', () => { n.open = !n.open; paint(); }, 'bf-link'); n.line = own('p', 'bf-gap', n.said, ' ', n.act); up.before(n.line); GAPS.push(n);
  });
  function gaps() {
    GAPS.forEach(g => {
      const ids = g.ids.filter(canHide), yes = ids.filter(approved).length, read = ids.length - yes;
      show(g.line, ids.length); say(g.said, [yes && N('gapApproved', yes), read && N('gapRead', read)].filter(Boolean).join(' ')); say(g.act, T(g.open ? 'gapHide' : 'gapShow')); g.act.setAttribute('aria-expanded', String(g.open));
    });
  }

  /* ---- the exact words: what changed in them alone, and the whole text one press further. Where nothing changed, the whole text at once. */
  const openers = [];
  function opens(b, box, ids, p, whole) {
    const fill = () => {
      const d = (p && p.diff) || {}, yes = D.yes && !(p && p.diff && byLook(p.id)), was = yes ? Y.entries : d.was || {}, moved = ids.filter(i => ITEMS[i] && (yes ? i in was : (d.moved || []).includes(i))), came = (d.came || []).filter(i => ids.includes(i) && !moved.includes(i)), went = whole ? d.went || [] : [];
      const text = () => [...ids.map(i => entry(i, { marks: false })), ids.some(i => ITEMS[i] && ITEMS[i].approve) ? el('p', '', T('wordsCount')) : ''];
      const bits = [...moved.map(i => [i, brief(i, was[i])]).filter(x => x[1]).map(([i, x]) => el('div', 'bf-bit', named(i), ...x.kids)), ...came.map(i => el('div', 'bf-bit', named(i), el('p', '', fresh(bare(ITEMS[i].text))))),
        ...went.filter(x => x[1]).map(([i, t]) => el('div', 'bf-bit', named(i), el('p', '', gone(bare(t)))))];
      box.replaceChildren(...(bits.length ? [...bits, ids.length ? late(T('wordsWhole'), text) : ''] : text()), button(T('wordsClose'), () => { turn(false); b.focus(); })); drawnFor = key();
    };
    const key = () => p && p.diff ? drawn[p.id] || 'yes' : ''; let drawnFor = '';
    const turn = on => { if (on) fill(); box.hidden = !on; b.setAttribute('aria-expanded', String(on)); };
    box.hidden = true; b.setAttribute('aria-expanded', 'false'); b.addEventListener('click', () => turn(box.hidden));
    return () => { if (!box.hidden && drawnFor !== key()) fill(); };
  }

  /* ---- the controls of a point */
  function controls(id) {
    const p = P[id], slot = k => $$('[data-kit="' + k + '"]', p.el), some = ['state', 'read', 'note'].flatMap(slot), all = k => slot(k).concat(p.box ? $$('[data-kit="' + k + '"]', p.box) : []);
    if (!some.length) {
      const kinds = 'onlyRead' in p.el.dataset ? ['state', 'read'] : ['state', 'read', 'note'], box = p.acts = own('div', 'bf-acts', ...kinds.map(k => { const s = el('span'); s.dataset.kit = k; return s; }));
      atEnd(p, box); if (!p.el.contains(box)) p.box = box;
    }
    p.states = all('state'); p.reads = all('read').map(s => { const b = button(T('read'), () => press(id)); s.append(b); return b; });
    p.states.forEach(s => s.classList.add('bf-state')); exact(p, some); p.notes = all('note').map(s => note(id, s));
  }
  /* one button in the row for the exact words of all that the point rests on */
  function exact(p, some) {
    const ids = [...new Set([p.el, ...$$('[data-promise]', p.el)].filter(e => !e.matches('button') && !e.closest('del')).flatMap(e => (e.dataset.promise || '').split(/\s+/).filter(Boolean)))], went = D.yes && Y.points[p.id] && Y.points[p.id].went;
    if (!ids.length && !(went && went.length)) return;
    const box = own('div', 'bf-words'), b = button(T('words'), () => {}, 'bf-open'); b.setAttribute('aria-label', T('words') + ': ' + ids.concat((went || []).map(x => x[0])).join(', '));
    if (p.acts) p.acts.append(b, box); else { const last = some[some.length - 1]; last.after(' ', b); atEnd(p, box); if (!p.el.contains(box)) p.shut.push(() => { if (!box.hidden) b.click(); }); }
    openers.push(opens(b, box, ids, p, true));
  }
  function press(id) {
    const on = !marked(id), b = P[id].reads[0];
    stay.delete(id); if (!on) stay.add(id);
    setRead(id, on); undo = on ? id : ''; paint();
    /* the control under the finger is gone with its point: the keyboard goes on at the next one */
    if (on && P[id].el.hidden && b) { const n = IDS.slice(IDS.indexOf(id) + 1).concat(IDS).find(x => !P[x].el.hidden && P[x].reads[0]); if (n) P[n].reads[0].focus({ preventScroll: true }); }
  }
  function note(id, slot) {
    const area = el('textarea'), text = el('p'), state = el('span'), hint = el('span', '', T(D.press ? 'noteHintGate' : 'noteHint')), gone = el('span', '', T('noteSent')), box = own('div', 'bf-note');
    const open = button(T('note'), () => { const on = box.hidden || !area.parentElement; if (on) { writing.add(id); edit(true); area.focus(); } else { writing.delete(id); box.hidden = !noteOf(id).trim(); if (!box.hidden) edit(false); } open.setAttribute('aria-expanded', String(!box.hidden)); filter(); });
    const finish = button(T('noteFinish'), () => { clearTimeout(timer); writing.delete(id); save(true); edit(false); box.hidden = !noteOf(id).trim(); open.setAttribute('aria-expanded', String(!box.hidden)); open.focus({ preventScroll: true }); paint(); });
    const again = button(T('noteEdit'), () => { writing.add(id); edit(true); area.focus(); });
    let timer = 0; area.rows = 3; area.setAttribute('aria-label', T('noteLabel') + ': ' + P[id].title); state.setAttribute('aria-live', 'polite'); open.setAttribute('aria-expanded', 'false');
    const save = done => marks.change(id, { note: area.value, note_h: P[id].h, note_done: done, title: P[id].title, note_at: now() });
    const edit = on => { box.hidden = false; if (on) { area.value = noteOf(id); box.replaceChildren(area, el('span', '', finish, ' ', state), hint); } else { say(text, noteOf(id)); box.replaceChildren(text, again, ...(marks.M[id].note_sent === noteOf(id).trim() ? [gone] : [])); } };
    area.addEventListener('input', () => { say(state, T('noteOpen')); clearTimeout(timer); timer = setTimeout(() => save(false), 700); });
    area.addEventListener('blur', () => { if (area.value !== noteOf(id)) { clearTimeout(timer); save(false); } });
    addEventListener('pagehide', () => { if (writing.has(id) && area.value !== noteOf(id)) save(false); });
    box.hidden = true; slot.append(open);
    const acts = slot.closest('.bf-acts'); if (acts) acts.append(box); else slot.append(box);
    /* a field that is being typed in is never replaced */
    return () => {
      if (writing.has(id)) { if (area.parentElement && document.activeElement !== area && area.value !== noteOf(id)) area.value = noteOf(id); return; }
      if (!noteOf(id).trim()) { box.hidden = true; box.replaceChildren(); } else if (unfinished(id)) { edit(true); say(state, T('noteOpen')); } else edit(false);
      open.setAttribute('aria-expanded', String(!box.hidden));
    };
  }

  IDS.forEach(controls);
  if (D.yes) IDS.forEach(id => { const p = P[id]; p.diff = sinceYes(p); if (p.diff) explain(p, p.diff); });

  /* ---------------------------------------------------------------- answering: the page says where, and answers.js keeps and sends what is picked
     Every word here comes from the data file or from the kit, so nothing that the page says stands for a question, an option or what Done sends. */
  const idsOf = e => e.dataset.question.split(/\s+/).filter(Boolean), asked = [], canAnswer = Object.create(null), saysHere = [], copies = [], keptHere = [];
  let A = null, tell = null, stays = false, quiet = 0, how = 'saved';
  if (D.send) {
    const words = (k, v) => k in D.send ? Object.keys(v || {}).reduce((s, n) => s.split('{' + n + '}').join(String(v[n])), D.send[k]) : T('ask' + k.charAt(0).toUpperCase() + k.slice(1), v);
    const cls = { old: 'bf-was', option: 'bf-opt', other: 'bf-opt-other', letter: 'bf-opt-key', text: 'bf-opt-text', advised: 'bf-tag', shown: '', legend: 'bf-lbl', options: 'bf-opts', area: 'bf-area', field: 'bf-field' };
    tell = (s, stay) => { clearTimeout(quiet); stays = !!stay; saysHere.forEach(e => say(e, s)); if (!stay) quiet = setTimeout(() => saysHere.forEach(e => say(e, '')), 8000); };
    A = bfAnswers({ key: 'bf-article-' + D.key + '-picks', Q: asked, T: words, el, rich, named: q => 'bf-q-' + q.id, cls, on: {
      place: () => document.querySelector('h1') || document.body, changed: () => { if (stays && !A.busy()) tell(''); paint(); }, paint: () => ready && paint(), say: tell,
      byHand: on => copies.forEach(e => show(e, on)), saving: (s, h) => { how = h; keptHere.forEach(e => say(e, s)); if (ready) status(); },
      others: () => [...new Set($$('[data-question]').filter(e => e.dataset.answer !== 'sent').flatMap(idsOf))].filter(id => !canAnswer[id])
    } });
    $$('[data-kit="answer"]').forEach(s => {
      const id = idsOf(s.closest('[data-question]'))[0], it = ITEMS[id]; if (!it || canAnswer[id]) return;
      const q = canAnswer[id] = { id, text: it.text, options: it.options && it.options.map(o => ({ text: o.text, letter: o.key.toUpperCase(), advised: !!o.pick })) };
      const box = own('div', 'bf-answer'), c = A.control(q, box), h = el('p', 'bf-asked', ...rich(it.text)); h.id = 'bf-q-' + id + '-h';
      box.append(h, c.old, ...c.parts); s.append(box); asked.push(q);
    });
  }
  /* what became of the answers stays until the reader goes on */
  if (A) document.addEventListener('click', e => { if (stays && !A.busy() && !e.target.closest('[data-kit="done"]')) tell(''); });
  /* Done with what it says, and the answers to copy where it cannot send */
  function doneIn(s) {
    const b = button(T('askDone'), () => {}, 'bf-done'), c = button(T('askCopy'), () => {}), area = own('textarea', 'bf-area'), said = own('span', 'bf-said');
    area.readOnly = true; area.rows = 4; area.hidden = c.hidden = true; area.setAttribute('aria-label', T('askHandTitle')); said.setAttribute('role', 'status');
    A.done(b); A.copy(c, area); copies.push(c); saysHere.push(said); s.append(b, c);
    if (!s.closest('[data-kit="bar"]')) { const kept = own('span', 'bf-saved'); keptHere.push(kept); s.append(kept); }
    s.append(said, area);
  }
  /* a question that is answered here says itself how it stands */
  function standAll() {
    if (!A) return;
    asked.forEach(q => A.show(q));
    $$('[data-question]').forEach(e => {
      const l = idsOf(e).map(id => canAnswer[id]); if (!l.length || !l.every(Boolean)) return;
      const st = l.every(A.sent) ? 'sent' : l.every(q => A.answer(q).done) ? 'picked' : 'open'; if (e.dataset.answer !== st) e.dataset.answer = st;
    });
  }

  /* ---- a promise on a button of the article, or in no point: its own button opens the exact words */
  $$('[data-promise]').forEach(e => {
    const ids = e.dataset.promise.split(/\s+/).filter(Boolean), at = e.closest('[data-point]'), p = at && P[at.dataset.point]; if (p && !e.matches('button')) return;
    const b = e.matches('button') ? e : button(T('words'), () => {}, 'bf-open');
    /* the words go below the line that names them, and never into a line, a heading or a row */
    let host = e; while (host.parentElement && host.matches('a, abbr, b, button, cite, code, em, h1, h2, h3, h4, h5, h6, i, label, mark, p, q, small, span, strong, summary, u, ins')) { if (host.matches('p, h1, h2, h3, h4, h5, h6, summary')) break; host = host.parentElement; }
    if (host.matches('table, thead, tbody')) host = host.closest('table'); else if (host.matches('tr')) host = host.cells[host.cells.length - 1] || host; else if (host.matches('ul, ol, dl') ) host = host.lastElementChild || host;
    const box = own('div', 'bf-words'); if (host.matches('p, h1, h2, h3, h4, h5, h6, table, summary')) host.after(box); else host.append(box);
    if (b !== e) { if (e.matches('table, thead, tbody, tr, ul, ol, dl')) box.before(b); else e.append(' ', b); b.setAttribute('aria-label', b.textContent + ': ' + ids.join(', ')); }
    openers.push(opens(b, box, ids, p, false));
    /* words that stand below a point and not in it go with it */
    if (p && !at.contains(box)) p.shut.push(() => { if (!box.hidden) b.click(); });
  });

  /* ---------------------------------------------------------------- questions: the page says how each stands */
  const Q = $$('[data-question]').map(e => { const tag = own('span', 'bf-tag'); return { el: e, tag }; });
  /* every id that the page asks at a place of its own */
  const ASKED = new Set($$('[data-question]').flatMap(idsOf));
  /* one that the data file holds an answer to is asked no more, and its answer stands below it */
  const settledBy = e => { const l = idsOf(e); return l.length && l.every(i => !canAnswer[i] && (stand(i).answer || stand(i).taken)) ? l : null; };
  Q.forEach(q => { (settledBy(q.el) || []).filter(i => !q.el.querySelector('[data-entry="' + CSS.escape(i) + '"]')).forEach(i => q.el.append(own('span', 'bf-answered', stand(i).taken ? ITEMS[i].text : T('answerIs', { answer: stand(i).answer })))); });
  const standing = q => q.el.dataset.answer === 'sent' || settledBy(q.el) ? 'sent' : q.el.dataset.answer === 'picked' ? 'picked' : 'open';
  const openQs = () => Q.filter(q => standing(q) !== 'sent');
  let at = null;
  /* the heading above a question, where both fit on the screen: the question is read with it */
  function over(e) {
    const own = e.closest('[data-point]') || e.closest('[data-part]') || e.parentElement, top = e.getBoundingClientRect().top;
    const h = $$('h1, h2, h3, h4, h5, h6', own).filter(x => !x.closest('[data-bf]') && x.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING).pop();
    return h && h.getClientRects().length && top - h.getBoundingClientRect().top < innerHeight / 3 ? h : e;
  }
  function next() {
    const l = openQs(); if (!l.length) return;
    const after = Q.indexOf(at); at = l.find(q => Q.indexOf(q) > after) || l[0]; go(at.el, over(at.el));
  }

  /* ---------------------------------------------------------------- moving about */
  const trail = []; let moving = null;
  /* leads to a place. `from` is what stands at the top of the screen then, else the place itself */
  function go(to, from) {
    const e = typeof to === 'string' ? document.getElementById(to) || (P[to] && P[to].el) : to; if (!e) return false;
    const here = scrollY, at = document.activeElement;
    IDS.forEach(id => { const x = P[id].el; if (x === e || x.contains(e) || e.contains(x)) stay.add(id); });
    /* a place in a part whose points are all hidden comes with them: a heading alone tells nothing */
    if (!IDS.some(id => P[id].el.contains(e))) parts.forEach(p => { if (p.el.contains(e) && p.ids.every(id => P[id].el.hidden)) p.ids.forEach(id => stay.add(id)); });
    filter();
    for (let d = e; d; d = d.parentElement) if (d.tagName === 'DETAILS') d.open = true;
    /* what a wide bar at the top covers is left free above the place */
    const see = from || e; shut(); trail.push({ y: here, at }); if (trail.length > 30) trail.shift(); bars();
    const over = () => Math.max(0, ...slots('bar').map(b => { const s = getComputedStyle(b); return /sticky|fixed/.test(s.position) && s.top !== 'auto' && b.offsetWidth > innerWidth / 2 ? b.offsetHeight : 0; }));
    const free = () => { const bar = over(); if (bar) ROOT.style.scrollPaddingTop = bar + 8 + 'px'; return bar; };
    free();
    const far = Math.abs(see.getBoundingClientRect().top) > 2 * innerHeight;
    /* the bar can take one more line once the page has moved, for the name of the part: what it covers then is moved out from under it */
    const settle = () => { const bar = free(), t = see.getBoundingClientRect().top; if (bar && t < bar && t > -bar) scrollBy({ top: t - bar - 8, behavior: 'instant' }); };
    const still = far || matchMedia('(prefers-reduced-motion: reduce)').matches; if (moving) moving.abort();
    /* only for this one move: when nothing moves, or the reader takes over, the page stays where it is */
    if (!still) {
      const mine = moving = new AbortController(), o = { signal: mine.signal, passive: true }; setTimeout(() => mine.abort(), 1500);
      addEventListener('scrollend', () => { mine.abort(); settle(); }, o); ['wheel', 'touchstart', 'pointerdown', 'keydown'].forEach(k => addEventListener(k, () => mine.abort(), o));
    }
    see.scrollIntoView({ block: 'start', behavior: still ? 'instant' : 'smooth' });
    if (still) requestAnimationFrame(() => requestAnimationFrame(settle));
    if (!e.matches('a, button, input, textarea, summary') && !e.hasAttribute('tabindex')) { e.tabIndex = -1; e.style.outline = 'none'; }
    e.focus({ preventScroll: true });
    return true;
  }
  function back() { const t = trail.pop(); if (!t) return; scrollTo({ top: t.y, behavior: 'auto' }); if (t.at && t.at.isConnected && t.at !== document.body) t.at.focus({ preventScroll: true }); bars(); }
  const target = a => { let id = a.getAttribute('href').slice(1); try { id = decodeURIComponent(id); } catch (e) {} return id && (document.getElementById(id) || (P[id] && P[id].el)); };
  document.addEventListener('click', e => {
    const a = e.target.closest && e.target.closest('a[href^="#"]'); if (!a || e.defaultPrevented || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const t = target(a); if (t) { e.preventDefault(); go(t); }
  });

  /* ---------------------------------------------------------------- the elements of the kit that stand where the page wants them */
  const slots = k => $$('[data-kit="' + k + '"]'), ups = [], tops = [];
  const place = (k, make) => slots(k).forEach(s => { const up = make(s); if (up) ups.push(up); });
  const shut = () => tops.forEach(f => f());
  slots('bar').forEach(b => {
    if (b.children.length) return;
    const part = k => { const s = el('span'); s.dataset.kit = k; return s; }, more = own('div', 'bf-more', ...['unread', 'changes', 'parts', 'back', 'saved'].map(part));
    const turn = button(T('more'), () => { more.classList.toggle('open'); turn.setAttribute('aria-expanded', String(more.classList.contains('open'))); }, 'bf-more-btn'); turn.setAttribute('aria-expanded', 'false');
    tops.push(() => { more.classList.remove('open'); turn.setAttribute('aria-expanded', 'false'); $$('.bf-parts', b).forEach(d => { d.open = false; }); });
    b.append(part('progress'), ...(Q.length ? [part('next')] : []), ...(A ? [part('done')] : []), part('saved'), turn, more, own('div', 'bf-sight', part('hidden'), part('undo')));
  });
  /* A page without a bar of the kit has these three at the lower edge, with as much room below its end. */
  const strip = !document.querySelector('.bf-sight') && IDS.length ? own('div', 'bf-strip', ...['hidden', 'undo'].map(k => { const s = el('span'); s.dataset.kit = k; return s; })) : null, room = own('div');
  if (strip) { strip.setAttribute('role', 'region'); strip.setAttribute('aria-label', T('sight')); document.body.append(room, strip); }
  place('progress', s => { const m = own('progress'), t = own('span'); s.classList.add('bf-progress'); s.append(m, t); m.max = IDS.length || 1; return () => { const read = IDS.filter(id => stateOf(id) === 'read').length; m.value = read; say(t, T('progress', { read, left: IDS.length - read, all: IDS.length })); m.setAttribute('aria-label', t.textContent); }; });
  place('next', s => { const b = button('', next); s.append(b); return () => { const l = openQs(), p = l.filter(q => standing(q) === 'picked').length; say(b, !l.length ? T('nextNone') : N('next', l.length) + (p ? ', ' + N('nextPicked', p) : '')); b.setAttribute('aria-disabled', String(!l.length)); }; });
  place('done', s => { if (A) doneIn(s); });
  place('unread', s => { const b = button(T('unreadOnly'), () => seeAll(only())); s.append(b); return () => b.setAttribute('aria-pressed', String(only())); });
  /* how many are hidden, and one button that shows them and hides them again, so that the keyboard stays on it */
  const hidden = () => IDS.filter(id => P[id].el.hidden).length;
  place('hidden', s => { const h = own('span', 'bf-hid'), b = button('', () => seeAll(only())); h.setAttribute('role', 'status'); s.append(h, ' ', b); return () => {
    const n = hidden(), back = !only() && chosen() === true && IDS.some(id => stateOf(id) === 'read'); show(s, n || back); say(h, n ? N('hidden', n) : ''); say(b, T(back ? 'hideRead' : 'showAll'));
  }; });
  const changed = () => $$(MARKS).some(e => !e.closest('.bf-key'));
  place('changes', s => { const b = button(T('changes'), () => { ROOT.dataset.changes = ROOT.dataset.changes === 'off' ? 'on' : 'off'; bars(); }); s.append(b); return () => { show(b, changed()); b.setAttribute('aria-pressed', String(ROOT.dataset.changes !== 'off')); }; });
  place('back', s => { const b = button(T('back'), back); s.append(b); return () => show(b, trail.length); });
  place('undo', s => { const b = button('', () => { const id = undo; undo = ''; setRead(id, false); stay.add(id); paint(); go(P[id].el); }); s.append(b); return () => { show(b, undo && marked(undo)); if (undo) { say(b, T('undo', { title: P[undo].title })); b.title = T('undoSay', { title: P[undo].title }); } }; });
  place('saved', s => { s.classList.add('bf-saved'); s.setAttribute('role', 'status'); });
  place('parts', s => {
    if (!parts.length) return null;
    const list = own('ul', 'bf-partlist', ...parts.map(p => { const a = el('a', '', p.el.dataset.part); a.href = '#' + encodeURIComponent(p.el.id); a.dataset.marks = ''; return el('li', '', a); }));
    if (!s.closest('[data-kit="bar"]')) { s.append(list); return null; }
    const sum = el('summary', '', T('parts')), d = own('details', 'bf-parts', sum, list); s.append(d);
    return () => { const a = list.querySelector('[aria-current]'); say(sum, T('parts') + (a ? ': ' + a.firstChild.textContent : '')); };
  });
  /* what the marks look like, in one line, each word in its own look */
  const key = () => own('p', 'bf-key', ...T('key').split(/(\{new\}|\{gone\})/).map(x => x === '{new}' ? el('ins', '', T('keyNew')) : x === '{gone}' ? el('del', '', T('keyGone')) : x));
  const anyMark = () => $$('ins, del').some(e => !e.closest('.bf-key'));
  place('key', s => () => s.replaceChildren(...(anyMark() ? [key()] : [])));
  const links = ids => ids.flatMap((id, i) => { const a = el('a', '', P[id].title); a.href = '#' + encodeURIComponent(P[id].el.id || id); return i ? [', ', a] : [a]; });
  /* there was a yes, and nothing to compare this page with */
  const noCompare = ['noArticle', 'noManifest'].includes(D.noCompare) ? T(D.noCompare) : '';
  place('news', s => { s.classList.add('bf-news'); return () => {
    const yes = IDS.filter(id => !Y.new.includes(id) && (id in Y.points || byHand.has(id))), look = D.yes ? [] : IDS.filter(id => stateOf(id) === 'changed' && !byHand.has(id)), fresh = D.yes ? [] : IDS.filter(id => { const o = opened.M[id]; return o && o.fresh && o.build === D.build && stateOf(id) !== 'read'; });
    const before = IDS.map(id => opened.M[id]).filter(o => o && o.build === D.build).map(o => o.was_build).find(Boolean), gone = before && !D.yes ? Object.values(opened.rest).filter(o => o && o.build === before && typeof o.title === 'string') : [];
    const line = (k, kids) => own('p', '', el('strong', '', T(k) + ': '), ...kids);
    s.replaceChildren(...[look.length && line('newsLook', links(look)), fresh.length && line('newsNew', links(fresh)), gone.length && line('newsGone', [gone.map(o => o.title).join(', ')]), yes.length && line('newsYes', links(yes)), Y.new.length && line('newsYesNew', links(Y.new.filter(id => id in P))), Y.gone.length && line('newsYesGone', [Y.gone.join(', ')]), noCompare && own('p', '', noCompare)].filter(Boolean));
    if (s.children.length && anyMark() && !slots('key').length) s.append(key());
  }; });
  /* A point that is gone is named near the top, and so is that nothing can be compared, also where the article has no place for the news. */
  if ((Y.gone.length || noCompare) && !slots('news').length) {
    const h = document.querySelector('h1'), over = h && h.closest('[data-point], [data-part]'), n = noCompare ? own('p', 'bf-news', noCompare) : own('p', 'bf-news', el('strong', '', T('newsYesGone') + ': '), Y.gone.join(', '));
    if (over) over.before(n); else if (h) h.after(n); else document.body.prepend(n);
  }
  /* Edits that the judge called a fix change nothing of what was approved: one line with their number, and one fold. */
  if (Y.fixes.length) {
    const d = late(N('fixes', Y.fixes.length), () => Y.fixes.filter(i => ITEMS[i]).map(i => el('div', 'bf-bit', named(i), ...(brief(i, Y.entries[i]) || { kids: [el('p', '', bare(ITEMS[i].text))] }).kids)), 'bf-fixes bf-all'), by = slots('key').concat(slots('news'))[0], all = slots('everything')[0]; d.dataset.bf = '';
    if (by) by.after(d); else if (all) all.before(d); else document.body.append(d);
  }
  place('everything', s => { s.append(late(T('everything'), () => [el('p', '', T('everythingNote')), el('h3', '', D.head.title), ...paras(D.head.intro), ...D.head.facts.map(f => el('p', '', f.label ? el('span', 'bf-lbl', f.label + ': ') : '', ...rich(f.value)))].concat(D.sections.map(x => {
    const kids = () => [x.face, x.note].filter(Boolean).flatMap(paras).concat(x.groups.flatMap(g => [g.name && el('p', 'bf-lbl', (g.id ? g.id + ' ' : '') + g.name), ...(g.note ? paras(g.note) : []), ...g.items.map(it => entry(it.id, { all: true }))].filter(Boolean)));
    return x.folded ? late(x.name, kids) : el('section', '', el('h3', '', x.name), ...kids());
  })), 'bf-all')); s.firstChild.dataset.bf = ''; });

  /* ---- an example to try. Its frame may run scripts and nothing else: it has no origin, so this page, its database and its sending are out of its reach, and it
     can open, send and lead nowhere. A browser lets it post a message all the same. The kit takes none that a script of it sends (see below), article.py refuses a script that names postMessage, and
     what starts to listen on this page after the kit hears none of them. What listened before does, and so does the app around the page. */
  let letIn; const tries = [], examples = slots('example').filter(s => D.examples && typeof D.examples[s.dataset.file] === 'string');
  if (examples.length) {
    /* no frame of this page may go to an address. It stands before the first example does, whose own page has none */
    const m = el('meta'); m.httpEquiv = 'Content-Security-Policy'; m.content = 'frame-src about:'; document.head.append(m);
    const isTheirs = w => { for (let up = null; w && w !== up; up = w, w = w.parent) if (tries.some(f => f.contentWindow === w)) return true; return false; };
    /* The one message that is taken from an example is the first of its frame. example.js sends it before any script of the example runs: the end of a channel that no script
       there can reach, over which it says that the reader really pressed in the example. */
    addEventListener('message', e => {
      if (!isTheirs(e.source)) return;
      e.stopImmediatePropagation(); const f = tries.find(x => x.contentWindow === e.source); if (!f || met.has(f)) return;
      met.add(f); const port = e.data === 'bf-press' && e.ports[0]; if (port) { tells.add(f); port.onmessage = () => pressed(f); }
    }, true);
    /* An example can call the focus to itself while the reader types. It is closed (inert) only while the focus is in a field that takes text, because a closed one is
       hidden from a screen reader too, and it opens when they leave the field, point at it or go on with Tab. The browser still gives a closed one the focus when its
       script asks, so then the focus goes back to the field.
       A tap that begins on an inert frame is lost, and no pointer comes near before it as a mouse does. So for a finger the frame is inert only while they type, and for a
       moment after, and a tap in a pause counts at once. One that took the focus without a press stays inert from then on, and its first tap is lost. */
    let field = null, finger = matchMedia('(pointer: coarse)').matches, typing = false, rests;
    const met = new Set(), shut = new Set(), tells = new Set(), caught = new Map();
    const set = (f, is) => { if (is) shut.add(f); else shut.delete(f); f.inert = is && !(finger && !typing && tells.has(f) && !caught.has(f)); };
    const close = is => tries.forEach(f => set(f, is));
    const types = () => { typing = true; clearTimeout(rests); rests = setTimeout(() => { typing = false; shut.forEach(f => set(f, true)); }, 400); close(true); };
    /* the word of a press can come a little after the focus went and was given back */
    const pressed = f => { if (performance.now() - caught.get(f) < 500) { caught.delete(f); set(f, false); f.focus({ preventScroll: true }); } else set(f, false); };
    addEventListener('pointerdown', e => { finger = e.pointerType !== 'mouse'; }, true);
    letIn = (f, s) => ['pointermove', 'pointerdown'].forEach(k => s.addEventListener(k, () => set(f, false)));
    const takesText = e => e.isContentEditable || e.matches('textarea, input:not([type=radio], [type=checkbox], [type=button], [type=submit], [type=reset], [type=image], [type=range], [type=color], [type=file])');
    const taken = () => shut.has(document.activeElement);
    document.addEventListener('focusin', e => { if (tries.includes(e.target)) return; field = takesText(e.target) ? e.target : null; close(!!field); });
    document.addEventListener('focusout', () => setTimeout(() => { if (!takesText(document.activeElement || document.body) && !taken()) close(false); }));
    document.addEventListener('keydown', e => { if (!takesText(e.target)) return; if (e.key === 'Tab') close(false); else types(); }, true);
    document.addEventListener('beforeinput', e => { if (takesText(e.target)) types(); }, true);
    addEventListener('blur', () => setTimeout(() => { const f = document.activeElement; if (!taken() || !field) return; if (!caught.has(f)) caught.set(f, performance.now()); set(f, true); field.focus({ preventScroll: true }); }));
  }
  examples.forEach(s => {
    const f = own('iframe', 'bf-example'); f.setAttribute('sandbox', 'allow-scripts'); f.title = s.title; f.srcdoc = D.examples[s.dataset.file]; tries.push(f);
    letIn(f, s);
    s.append(f, own('p', 'bf-example-note', T('exampleNote')));
  });

  place('report', s => { s.append(D.report ? late(T('report'), () => [el('p', '', T('reportNote')), el('div', 'bf-report', D.report)], 'bf-all') : own('p', '', T('reportNone'))); s.firstChild.dataset.bf = ''; });

  /* ---- where the points stood, when all of them are read and gone */
  if (IDS.length) {
    const told = own('p'), also = own('p'), n = own('div', 'bf-allread', told, also), end = document.querySelector('[data-kit="gate"]');
    say(told, T('allRead')); if (end) n.append(button(T('allReadGate'), () => go(end)));
    let up = P[IDS[0]].el; for (let e = up.parentElement; e; e = e.parentElement) if (e.matches('[data-part], table, ul, ol, dl, details, p')) up = e;
    up.before(n); n.setAttribute('role', 'status');
    ups.push(() => { const all = IDS.every(id => stateOf(id) === 'read') && hidden() > 0, left = IDS.filter(id => !P[id].el.hidden && (unfinished(id) || (waiting(id) && !holdsEnd(P[id].el)))).length; show(n, all); show(also, left); say(also, left ? N('allReadBut', left) : ''); });
  }

  /* ---- what a final gate shows from its data. final.py found it, and changed.py the changed words */
  const F = D.final || {}, PIECE = { same: t => t, gone: t => el('s', 'bf-word-gone', spoken('markGone'), t), new: t => el('b', 'bf-word-new', spoken('markNew'), t) };
  const failed = { fail: 'promiseFailed', unproven: 'promiseUnproven', unchecked: 'promiseUnchecked' };
  /* one promise: its exact words, what was seen, and the rest of it behind a fold. The first two are no <p>, so that the space that the page gives its paragraphs
     does not make a wall of a long list */
  function proved(p, tag) {
    const it = ITEMS[p.id], n = el(tag, 'bf-proved', ...(it ? paras(it.text).map(p => el('div', '', ...p.childNodes)) : [el('div')])), more = el('div');
    n.lastChild.append(' ', el('span', 'bf-id-line', p.id));
    if (failed[p.result]) n.append(el('p', '', el('strong', '', T(failed[p.result]))));
    if (p.seen) n.append(el('div', 'bf-seen', el('span', 'bf-lbl', T('promiseSeen') + ' '), ...rich(p.seen)));
    if (p.steps) more.append(el('p', '', el('span', 'bf-lbl', T('promiseSteps') + ' '), ...rich(p.steps)));
    if (it) rest(it, more);
    if (more.childNodes.length) n.append(late(T('promiseRest'), () => [more], 'bf-rest'));
    return n;
  }
  place('promises', s => { const l = F.promises || [], d = late(N('promisesAll', l.length), () => [el('p', '', T('promisesNote')), el('ol', '', ...l.map(p => proved(p, 'li')))], 'bf-all bf-exact'); d.dataset.bf = ''; s.append(d); });
  place('edits', s => {
    const { all: l = [], design } = F.edits || {}, one = e => el('div', 'bf-edit',
      el('p', 'bf-edit-name', ...rich(e.title), e.title && ' ', el('span', 'bf-id-line', e.id), e.what === 'added' && el('span', 'bf-tag', T('editAdded')), e.what === 'removed' && el('span', 'bf-tag', T('editRemoved'))),
      e.what === 'unknown' && el('p', '', T('editUnknown')),
      ...e.rows.map(r => el('p', '', ...r.flatMap(([k, t], i) => i ? [' ', PIECE[k](t)] : [PIECE[k](t)]))),
      e.also.length && el('p', '', T('editAlso', { ids: e.also.join(', ') })), !e.rows.length && !e.also.length && el('p', '', T('editSame')));
    const d = late(N('edits', l.length), () => [el('p', 'bf-edit-key', PIECE.gone(T('editGone')), ' ', PIECE.new(T('editNew'))), ...l.map(one)], 'bf-all bf-exact'); d.dataset.bf = '';
    if (design) { const a = el('a', '', T('editsDesign')); a.href = design; a.target = '_blank'; a.rel = 'noopener'; s.append(own('p', 'bf-design', a)); }
    s.append(d);
  });
  place('checks', s => {
    const l = F.checks || [], said = c => T('check_' + c.result) || c.result; if (!l.length) { s.append(own('p', '', T('checksNone'))); return; }
    const row = c => el('tr', c.result === 'passed' || c.result === 'passed_later' ? '' : 'bf-odd', el('td', '', ...rich(c.proves)), el('td', '', said(c)));
    s.append(own('table', 'bf-checks', el('thead', '', el('tr', '', el('th', '', T('checksWhat')), el('th', '', T('checksResult')))), el('tbody', '', ...l.map(row))));
    const d = late(T('checksCommands'), () => l.map(c => el('p', '', ...rich(c.said), c.state && el('br'), ...(c.state ? rich(c.state) : []))), 'bf-all bf-exact'); d.dataset.bf = ''; s.append(d);
  });
  place('cautions', s => {
    const c = F.cautions || {}, bad = c.promises || [], b = own('div', 'bf-cautions', el('p', 'bf-lbl', T('cautions')), ...(c.lines || []).flatMap(l => {
      /* the commits or records that a warning is about stand in a fold right under it, and never the warning */
      const w = (c.which || []).find(x => x.under === l); if (!w) return paras(l);
      const d = own('details', 'bf-which', el('summary', '', T(w.of === 'records' ? 'whichRecords' : 'whichCommits')), ...paras(w.lines)); d.dataset.bf = ''; return [...paras(l), d];
    }));
    if (bad.length) b.append(el('p', '', el('strong', '', N('cautionsPromises', bad.length))), el('ul', '', ...bad.map(p => proved(p, 'li'))));
    b.setAttribute('role', 'group'); b.setAttribute('aria-label', T('cautions')); s.append(b);
  });

  /* ---- Approve and Reject are made by gate.js, which only a page with a checked gate has. A draft has none. */
  place('gate', s => {
    if (!D.press) { s.append(own('p', '', T('gateDraft'))); return null; }
    return bfGate({ slot: s, key: 'bf-article-' + D.key + '-gate', press: D.press, own, button, say, show, notes: unsentNotes, sent: notesSent });
  });

  /* ---- what waits behind a link, and which part is being read */
  const ways = $$('a[data-marks][href^="#"]').map(a => { const c = own('span', 'bf-count'); a.append(c); return { a, c, to: target(a) }; }).filter(w => w.to);
  function count(w) {
    const ids = IDS.filter(id => w.to === P[id].el || w.to.contains(P[id].el)), by = s => ids.filter(id => stateOf(id) === s).length, waits = openQs().filter(q => w.to === q.el || w.to.contains(q.el)).length;
    const said = [by('unread') && T('partUnread', { n: by('unread') }), by('changed') && T('partChanged', { n: by('changed') }), waits && T('partWaits', { n: waits })].filter(Boolean);
    say(w.c, said.length ? said.join(', ') : ids.length ? T('partRead') : '');
  }
  let frame = 0;
  function here() {
    frame = 0; let cur = null, top = -Infinity; ways.forEach(w => { const r = w.to.getBoundingClientRect(); if (r.height && r.top <= innerHeight * .4 && r.top > top) { top = r.top; cur = w.to; } });
    ways.forEach(w => { if (w.to === cur) w.a.setAttribute('aria-current', 'location'); else w.a.removeAttribute('aria-current'); }); bars();
  }
  if (ways.length) ['scroll', 'resize'].forEach(k => addEventListener(k, () => { if (!frame) frame = requestAnimationFrame(here); }, { passive: true }));

  /* ---------------------------------------------------------------- paint */
  function filter() {
    IDS.forEach(id => { const h = hides(id); show(P[id].el, !h); if (P[id].box) show(P[id].box, !h); P[id].below.forEach(n => show(n, !h)); if (h) P[id].shut.forEach(f => f()); });
    gaps(); bars();
    if (strip) { show(strip, [...strip.children].some(s => !s.hidden && [...s.querySelectorAll('button')].some(b => !b.hidden))); room.style.height = strip.offsetHeight + 'px'; }
  }
  function status() {
    const all = [marks.state(), opened.state(), view.state()], s = all[0], wait = s.mode === 'live' && !s.synced;
    const k = all.some(x => x.failed) || how === 'not' || how === 'none' ? 'saveFailed' : all.some(x => x.busy) || how === 'saving' ? 'saving' : wait ? (s.late ? 'notLoaded' : 'loading') : s.mode === 'live' ? 'saved' : s.mode === 'local' ? 'savedLocal' : 'loading';
    slots('saved').forEach(e => { e.dataset.saved = k; say(e, T(k)); });
  }
  /* that a closed fold of the article holds a changed word is said on the fold */
  function folds() {
    $$('details').forEach(d => {
      if (d.closest('[data-bf]')) return;
      const s = d.querySelector(':scope > summary'), has = !!d.querySelector('ins, del, .bf-told, .bf-before') || $$('[data-point]', d).some(e => Y.new.includes(e.dataset.point)), tag = s && s.querySelector(':scope > .bf-holds');
      if (s && has && !tag) s.append(own('span', 'bf-holds', T('holdsChange'))); else if (tag && !has) tag.remove();
    });
  }
  const bars = () => ups.forEach(f => f());
  function paint() {
    standAll();
    IDS.forEach(id => {
      const p = P[id], st = stateOf(id), l = byLook(id) && st === 'changed' ? last(id) : null, k = l ? l.h : '';
      if (p.el.dataset.state !== st) p.el.dataset.state = st;
      /* a pressed button Read says it already */
      p.states.forEach(s => say(s, saysState(id)));
      p.reads.forEach(b => b.setAttribute('aria-pressed', String(marked(id)))); p.notes.forEach(f => f());
      if (byLook(id) && (drawn[id] || '') !== k) {
        if (drawn[id]) { p.below.splice(0).forEach(n => n.remove()); if (!byHand.has(id)) plain(p.el); }
        drawn[id] = k; p.diff = l && l.h !== p.h ? sinceLook(p, l) : null; if (p.diff && !byHand.has(id)) explain(p, p.diff);
      }
    });
    Q.forEach(q => { const st = standing(q); q.tag.className = 'bf-tag ' + (st === 'open' ? 'waits' : st); say(q.tag, T(st === 'sent' && (settledBy(q.el) || []).some(i => stand(i).taken) ? 'taken' : st === 'open' ? 'waits' : st === 'picked' ? 'picked' : 'answered')); if (!q.tag.isConnected) (q.el.querySelector('.bf-asked') || q.el).append(q.tag); });
    openers.forEach(f => f()); ways.forEach(count); folds(); filter(); status();
    document.dispatchEvent(new CustomEvent('bf-kit'));
  }
  /* the ground of the page behind a bar that stays in sight, so that no text shines through it */
  function ground() {
    [...slots('bar'), ...(strip ? [strip] : [])].forEach(b => { let e = b.parentElement, c = ''; for (; e; e = e.parentElement) { const x = getComputedStyle(e).backgroundColor; if (x && !/^(transparent|rgba\(.*, 0\))$/.test(x)) { c = x; break; } } if (c) b.style.setProperty('--kit-behind', c); else b.style.removeProperty('--kit-behind'); });
  }

  ROOT.dataset.changes = 'on'; ready = true;
  marks.unsent(); opened.unsent(); view.unsent(); paint(); ground(); here();
  new MutationObserver(() => paint()).observe(document.body, { subtree: true, attributes: true, attributeFilter: ['data-answer'] });
  new MutationObserver(ground).observe(ROOT, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', ground);
  addEventListener('hashchange', () => { const h = location.hash.slice(1); if (h) go(h); });
  if (location.hash.length > 1 && go(location.hash.slice(1))) { trail.length = 0; bars(); }
  marks.start(); opened.start(); view.start(); if (A) A.start();
  window.bfKit = Object.freeze({ go, state: id => id in P ? stateOf(id) : '' });
}
