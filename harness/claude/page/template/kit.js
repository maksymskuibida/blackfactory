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
     data-version="2"           on a decision in a list of changes: the kit writes the version in which it came behind it, in the look of that version
                                While that version is off, the decision is counted in one line below the list, which shows it
     data-live                  on an element that a script of the page writes into: its words are not compared with those of an earlier visit
     <a href="#id" data-marks>  gets what waits behind it: unread, changed, waiting for an answer. aria-current stands on the one being read
   Where something of the kit stands, each on an empty element, anywhere, as often as wanted
     data-kit="bar"             all of the next eight in one bar that stays in sight, and Done where questions are answered. How many read points are hidden,
                                Show all and the way to take a read mark back always stand in it. Without a bar these three stand at the lower edge of the screen
     data-kit="progress" "next" "unread" "changes" "parts" "back" "undo" "saved"
     data-kit="news"            what changed since the last yes, or before there is one since the reader last looked, with links, and what is gone. Without it a
                                line below the first heading names the points that are gone since the last yes
     data-kit="key"             one line: what the marks of a change look like. Where the data names earlier versions, each has a switch there for its marks. Without
                                this place and without the news the switches stand below the first heading
     data-kit="decisions"       in the heading of that list: how many decisions are shown, such as "3 decisions"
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
   is a yes and a second version, what changed is marked against the words the reader last marked as read, else against the version they opened before this one. */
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
  const Y = Object.assign({ new: [], gone: [], points: {}, entries: {}, marks: {}, had: {}, fixes: [], corrected: [] }, D.yes || D.since); ['points', 'entries', 'marks', 'had'].forEach(k => { Y[k] = Object.assign(Object.create(null), Y[k]); });
  /* ---------------------------------------------------------------- the versions that the reader was shown, and the switch of each
     article.py found what came with which (by_version). The version 0 is what came before the first one that is known. Without a yes, `since` says what differs from the first. */
  const V = D.versions || null, STEPS = V ? V.steps.map(s => ({ entered: [], ...s, points: Object.assign(Object.create(null), s.points), entries: Object.assign(Object.create(null), s.entries) })) : [], DAYS = new Map(V ? V.days.map(([v, at, ok]) => [v, { at, ok }]) : []);
  const isOk = v => !!(DAYS.get(v) || {}).ok;
  /* A choice is kept with the number of its version and its time. The numbers start again when a gate of another kind had the name, and an article can be linked once more in its round,
     so a choice that is older than what it is about counts for nothing. */
  const shownAt = v => Date.parse((DAYS.get(v || V.before - 1) || {}).at) || 0, chosenOn = (k, v) => String((view.M[ALL] || {})[k] || '').split(' ').map(x => x.split('@')).filter(([n, at]) => n === (v ? String(v) : '0.' + V.before) && Date.parse(at) >= shownAt(v)).map(x => x[1])[0], inList = (k, v) => !!chosenOn(k, v);
  /* those since the last yes are on and the approved ones off, until the reader says otherwise. Only what differs from that is kept */
  const isOn = v => isOk(v) ? inList('v_on', v) : !inList('v_off', v);
  function turnVersions(l, on) {
    const pick = (k, ok) => LEGEND.filter(v => isOk(v) === ok && (l.includes(v) ? on === ok : inList(k, v))).map(v => (v || '0.' + V.before) + '@' + (l.includes(v) ? now() : chosenOn(k, v))).join(' ');
    view.change(ALL, { v_on: pick('v_on', true), v_off: pick('v_off', false), v_at: now() }); paint();
  }
  /* five looks, and after the last they start again. The version 0 has one of its own */
  const look = v => 'bf-v' + (v ? (v - 2) % 5 + 1 : 0), inV = (k, v, more) => T(k + (v ? 'In' : 'Before'), { n: v || V.before, ...more });
  const day = v => dayOf((DAYS.get(v) || {}).at), dayOf = at => { const d = new Date(at || ''), lang = ROOT.lang || 'en-GB', o = { day: 'numeric', month: 'long' }; if (isNaN(d)) return ''; /* the year only where the day alone could be another one */ if (Math.abs(Date.now() - d) > 2.6e10) o.year = 'numeric'; try { return d.toLocaleDateString(/^en$/i.test(lang) ? 'en-GB' : lang, o); } catch (e) { return d.toLocaleDateString('en-GB', o); } };
  /* `l`: the versions that an element tells of. It is quiet while all of them are off */
  const tag = (e, l) => { l = [...new Set([l].flat())].filter(v => v !== undefined); if (l.length) e.dataset.v = l.join(' '); if (l.length === 1) { e.classList.remove(...[0, 1, 2, 3, 4, 5].map(n => 'bf-v' + n)); e.classList.add(look(l[0])); } return e; };
  const hush = root => $$('[data-v]', root).forEach(e => { const off = !e.dataset.v.split(' ').some(v => isOn(+v)); if (e.hasAttribute('data-off') !== off) e.toggleAttribute('data-off', off); });
  const ver = (v, text) => tag(own('span', 'bf-ver', text), v);
  /* A point is as it was approved when nothing of it differs from the article of the last yes, and then only what came before that yes counts. The steps of a point are those
     in which it changed since it last came. */
  const unchanged = id => !!D.yes && !Y.new.includes(id) && !(id in Y.points) && !byHand.has(id);
  const born = id => STEPS.reduce((n, s, i) => s.new.includes(id) ? i : n, -1), bornIn = id => born(id) < 0 ? undefined : STEPS[born(id)].v;
  const stepsAt = id => STEPS.slice(born(id) + 1).filter(s => id in s.points && (!unchanged(id) || isOk(s.v)));
  /* The two stories of a text. `open`: what it said at the last yes (`was`), and before each version since then that changed it. `old`: what it said before each approved one.
     `start`: a version with which all of it came. The story of an entry, which can also come to the point `at` that newly rests on it: */
  const told = (steps, text) => steps.map(s => ({ v: s.v, text: text(s) })).filter(x => x.text !== undefined);
  function storyOf(id, at) {
    const place = (test, l) => STEPS.reduce((n, s, i) => l.includes(s) && test(s) ? i : n, -1), from = Math.max(place(s => s.entered.includes(id), STEPS), at === undefined ? -1 : place(s => (s.points[at].came || []).includes(id), stepsAt(at)));
    const start = from < 0 ? undefined : STEPS[from].v, fresh = from >= 0 && !isOk(start), past = ok => told(STEPS.slice(from + 1).filter(s => isOk(s.v) === ok && id in s.entries), s => bare(s.entries[id]));
    return fresh ? { open: { past: past(false), start }, old: { past: [] }, whole: at !== undefined && born(at) >= from } : { open: { was: id in Y.entries ? bare(Y.entries[id]) : undefined, past: past(false) }, old: { past: past(true), start } };
  }
  const storyOfPoint = id => { const l = stepsAt(id), past = ok => told(l.filter(s => isOk(s.v) === ok), s => s.points[id].text); return { open: { was: Y.new.includes(id) ? undefined : (Y.points[id] || {}).text, past: past(false) }, old: { past: Y.new.includes(id) ? [] : past(true) } }; };
  const changes = s => s.open.was !== undefined || s.open.start !== undefined || s.old.past.length > 0 || s.old.start !== undefined, versionsOf = s => [s.old.start, s.open.start, ...(s.open.start !== undefined || s.open.was !== undefined ? s.open.past : []).map(x => x.v), ...s.old.past.map(x => x.v)].filter(v => v !== undefined);
  /* the word of a mark, for who cannot see its look */
  const spoken = (k, v) => own('span', 'bf-sr', ' ' + (v === undefined ? T(k) : inV(k, v)) + ' ');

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
  const late = (name, fill, cls) => { const d = el('details', cls || '', el('summary', '', name)); d.dataset.live = ''; d.addEventListener('toggle', () => { if (d.open && !d.dataset.full) { d.dataset.full = '1'; d.append(...fill()); if (V) hush(d); } }); return d; };
  /* One entry as it stands in the data file, and nothing in it is read as markup. `marks`: its first text is marked against the last yes. `all`: with the
     session that wrote it, which says nothing about the design and stands only in the fold with everything. */
  function entry(id, { marks = true, all = false, at } = {}) {
    const it = ITEMS[id]; if (!it) return own('p', 'bf-entry', T('wordsNone', { id }));
    const said = el('div', 'bf-entry-text', ...paras(it.text)), e = own('div', 'bf-entry', named(id), said);
    if (marks && V) { const l = storyOf(id, at); if (changes(l) && !l.whole) followed(said, l, n => said.append(n), 'entryDetails'); } else if (marks && id in Y.entries) against(said, Y.entries[id]);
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
        if (k.localName === 'ins') fresh.push({ at, end: s.length, el: k });
      });
    })(root);
    return { list: cut(s), spots, fresh, raw: s, text: s.split(/\s+/).filter(Boolean).join(' ') };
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
  const gone = (t, v) => tag(el('del', 'bf-auto', spoken('markGone', v), t), v), fresh = (t, v) => tag(el('ins', 'bf-auto', spoken('markNew', v), t), v);
  /* a blank before words that are gone where the text has none, and none after them before a full stop or a comma. `left` and `right`: the signs beside them */
  const fit = (d, text, left, right) => { if (left && /\S/.test(left) && !/[(\["'\u201c\u2018]/.test(left) && /^[\p{L}\p{N}]/u.test(text)) d.classList.add('bf-apart'); if (right && /[.,;:!?)\]]/.test(right)) d.classList.add('bf-close'); return d; };
  const before = (was, v) => tag(own('details', 'bf-before', el('summary', '', v === undefined ? T('before') : inV('readBefore', v)), el('p', '', was)), v);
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
  /* An earlier text is known as its words and which of them stood in a table, and not in which cell. So nobody can tell for sure in which cell a gone word stood, or which of two
     rows with the same words is the new one. A text in which a change touches a table of now or of then, or stands right beside one, is `torn`: it stands plain, with its earlier
     words in a fold. `celled` finds the words that stand in a table, `inTable` tells it of a word by its place, and `cellsThen` gives it for an earlier text. */
  function celled(root, { list, spots }) {
    let i = 0;
    list.forEach(x => {
      while (i < spots.length - 1 && spots[i].at + spots[i].node.length <= x.at) i++;
      const e = spots[i].node.parentElement, c = e && e.closest('td, th, table'); x.cell = !!c && (c === root ? c.matches('table') : root.contains(c));
    });
  }
  /* Which words of an element stand in a table, as `3-5 9-12`: places among the words between blanks, as article.py counts them (cells_of). */
  function cellsOf(root, now) {
    celled(root, now); const out = [], text = now.spots.length ? now.raw : ''; let n = 0, i = 0;
    for (const m of text.matchAll(/\S+/g)) { while (i < now.list.length && now.list[i].end <= m.index) i++; if ((now.list[i] || {}).cell) { const x = out[out.length - 1]; if (x && x[1] === n - 1) x[1] = n; else out.push([n, n]); } n++; }
    return out.map(x => x.join('-')).join(' ');
  }
  /* The earlier texts of points with their words in tables. Of an article from before 0.1.11 these are not known. Where two points said the same, the words of both count. */
  const CELLS = new Map(), heldCells = x => { if (x && typeof x.text === 'string' && typeof x.cells === 'string' && x.cells) CELLS.set(x.text, (CELLS.get(x.text) || '') + ' ' + x.cells); };
  [...Object.values(Y.points), ...STEPS.flatMap(s => Object.values(s.points))].forEach(heldCells);
  function cellsThen(was, list, cells = CELLS.get(was)) {
    const held = (cells || '').split(' ').map(x => x.split('-').map(Number)).filter(x => x.length === 2), at = Array.from(was.matchAll(/\S+/g), m => m.index); let n = 0;
    const all = held.length ? list.map(x => { while (n < at.length - 1 && at[n + 1] <= x.at) n++; return held.some(([a, b]) => a <= n && n <= b); }) : []; return i => !!all[i];
  }
  /* Of equal words beside a run nobody can tell which went or came: the run could stand as far to either side as `slid` says. */
  const slid = (r, n, runs, then, now) => {
    const gone = r.to === r.from, l = gone ? then : now, a = gone ? r.old : r.from, z = gone ? r.end : r.to, p = runs[n - 1], q = runs[n + 1], room = [p ? r.from - p.to : r.from, q ? q.from - r.to : now.length - r.to]; if (!gone && r.end > r.old) return [0, 0];
    let left = 0, right = 0; while (left < room[0] && l[a - 1 - left] === l[z - 1 - left]) left++; while (right < room[1] && l[a + right] === l[z + right]) right++; return [left, right];
  };
  const torn = (runs, then, now, inTable, wasInTable) => runs.some((r, n) => {
    const [left, right] = slid(r, n, runs, then, now); for (let i = r.from - 1 - left; i <= r.to + right; i++) if (inTable(i)) return true;
    for (let i = r.old - left; i < r.end + right; i++) if (wasInTable(i)) return true; return false;
  });
  /* Marks what differs from the words that stood there. The words stay in their elements, each run is only wrapped. What is mostly new stays plain, with its earlier words in a fold, which `fold` makes of them. */
  function colour(root, was, put, fold = before) {
    const then = cut(was), now = beforeMarks(root, then), hand = !!root.querySelector('ins, del'), runs = now.runs && !hand ? calm(now.runs) : now.runs;
    celled(root, now); const left = (runs || []).map(r => r.end > r.old && stands(r, then, now) ? { ...r, old: r.end } : r).filter(size);
    if (!runs || torn(left, then.map(x => x.w), now.list.map(x => x.w), i => (now.list[i] || {}).cell, cellsThen(was, then)) || (!hand && runs.reduce((n, r) => n + r.to - r.from, 0) * 2 > now.list.length)) { put(fold(was)); return; }
    const edits = [];
    runs.forEach(r => {
      const at = now.list[r.from], end = now.list[r.from - 1];
      if (r.end > r.old && !stands(r, then, now)) edits.push({ at: at ? at.at : end ? end.end : 0, gone: was.slice(then[r.old].at, then[r.end - 1].end) });
      if (r.to > r.from) edits.push({ at: at.at, end: now.list[r.to - 1].end });
    });
    wrap(now.spots, edits, put);
  }
  /* Puts marks into the text. An edit is a run of new words, [at, end), or words that are gone and stood at `at`, each with its version where that is known. */
  function wrap(spots, edits, put) {
    const unseen = [];
    spots.slice().reverse().forEach(({ node, at, del }) => {
      const stop = at + node.length, drawn = !node.parentElement || node.parentElement.closest('svg');
      edits.slice().reverse().forEach(e => {
        if (e.gone !== undefined) {
          if (e.done || drawn || e.at < at || e.at > stop) return;
          e.done = true; if (del) del.before(gone(e.gone, e.v)); else { const d = fit(gone(e.gone, e.v), e.gone, node.nodeValue[e.at - at - 1], node.nodeValue[e.at - at]); node.splitText(e.at - at).before(d); } return;
        }
        const from = Math.max(e.at, at), to = Math.min(e.end, stop, at + node.length); if (from >= to || !node.nodeValue.slice(from - at, to - at).trim()) return;
        if (drawn) { unseen.push(e.v); return; }
        if (del || node.parentElement.closest('ins')) return;
        const mid = node.splitText(from - at); mid.splitText(to - from); const s = fresh('', e.v); mid.replaceWith(s); s.append(mid);
      });
    });
    /* in a drawing no mark can stand, so a line says it */
    unseen.push(...edits.filter(e => e.gone !== undefined && !e.done).map(e => e.v)); if (unseen.length) put(tag(own('p', 'bf-told', T('pointChanged')), unseen));
  }
  /* ---- the versions of a text. What is marked comes from one comparison alone, of the text of the last yes with the one of now. The versions in between say only which colour
     a mark has, so no slip in following a word can leave it without one. Where its version is not sure, it is the last one that changed the words.
     `past`: what the text said before each version that changed it, the oldest first, as { v, text }. `is`: its words now. `start`: the version with which all of it came. It
     gives the version of each word that came (`came`) and of each of the first ones that went (`went`), and all that went, with its words. */
  function trace(past, is, start) {
    let text = past.length ? past[0].text : '', a = past.length ? cut(text) : is, cells = a.map((x, src) => ({ v: start, src })); const went = [], lost = [], last = past.length ? past[past.length - 1].v : start;
    past.forEach(({ v }, n) => {
      const then = past[n + 1] ? past[n + 1].text : null, b = then === null ? is : cut(then), B = b.map(x => x.w), got = differ(a.map(x => x.w), B, true), runs = got ? calm(got) : [{ from: 0, to: b.length, old: 0, end: a.length }], next = []; let i = 0;
      runs.forEach(r => {
        while (i < r.old) next.push(cells[i++]);
        for (; i < r.end; i++) if (cells[i].src !== undefined) went[cells[i].src] = v;
        for (let j = r.from; j < r.to; j++) next.push({ v }); if (r.end > r.old) lost.push({ v, text: text.slice(a[r.old].at, a[r.end - 1].end) });
      });
      while (i < a.length) next.push(cells[i++]);
      /* beside the same word of another version nobody can tell which of the two came with which */
      const doubt = (x, y) => { if (B[x] === B[y] && next[x].v !== undefined && next[y].v !== undefined && next[x].v !== next[y].v) next[x] = next[y] = { v: last }; };
      runs.filter(r => r.end === r.old).forEach(r => { if (r.from) doubt(r.from - 1, r.to - 1); if (r.to < b.length) doubt(r.to, r.from); });
      cells = next; a = b; text = then;
    });
    return { came: cells.map(c => c.v), went, lost, last };
  }
  /* One comparison, as marks in the order of the words: { at, to, v } for new words of `is`, and { at, text, v } for words of `was` that stood before the word `at`. `goes` leads from a place
     in `was` to the one in `is`, and `kept` from a word to the same one there. Null when it is mostly new, or torn between the cells of a table. */
  function compare(was, is, { past }, inTable = i => (is[i] || {}).cell) {
    const a = cut(was), A = a.map(x => x.w), I = is.map(x => x.w), got = differ(A, I), runs = got && calm(got), t = trace(past, is), marks = [], kept = [];
    if (!runs || torn(runs, A, I, inTable, cellsThen(was, a)) || runs.reduce((n, r) => n + r.to - r.from, 0) * 2 > is.length) return null;
    let i = 0, j = 0; const same = to => { while (i < to) kept[i++] = j++; };
    runs.forEach(r => {
      same(r.old); const known = [...new Set([...t.came.slice(r.from, r.to), ...Array.from({ length: r.end - r.old }, (_, n) => t.went[r.old + n])].filter(v => v !== undefined))], sure = v => v !== undefined ? v : known.length === 1 ? known[0] : t.last;
      const parts = (from, to, of) => { const l = []; for (let n = from; n < to; n++) { const v = sure(of[n]), x = l[l.length - 1]; if (x && x.v === v) x.to = n + 1; else l.push({ from: n, to: n + 1, v }); } return l; };
      parts(r.old, r.end, t.went).forEach(x => marks.push({ at: r.from, text: was.slice(a[x.from].at, a[x.to - 1].end), v: x.v })); parts(r.from, r.to, t.came).forEach(x => marks.push({ at: x.from, to: x.to, v: x.v })); i = r.end; j = r.to;
    });
    same(a.length); return { marks, kept, goes: at => { for (const r of runs) { if (at <= r.old) return at + r.from - r.old; if (at < r.end) return r.from; } return at + is.length - a.length; } };
  }
  const whole = (is, past, start) => trace(past, is, start).came.reduce((l, v, i) => { const x = l[l.length - 1]; if (x && x.v === v) x.to = i + 1; else l.push({ at: i, to: i + 1, v }); return l; }, []);
  /* All marks of a text, and the earlier texts of what is mostly new, as { was, v, vs }. The marks of the approved versions come from a comparison of their own, of the first known text with
     the one of the yes. They are laid onto the words that stand since then, beside the marks since the yes and never in place of one. */
  function marksOf(is, text, { open, old }) {
    const marks = [], folds = [], fold = (was, past) => folds.push({ was, v: past[0].v, vs: past.map(x => x.v) });
    if (open.start !== undefined) return { marks: whole(is, open.past, open.start), folds };
    const since = open.was === undefined ? null : compare(open.was, is, open), yes = open.was === undefined ? text : open.was;
    if (since) marks.push(...since.marks); else if (open.was !== undefined) { if (open.past.length) fold(open.was, open.past); else folds.push({ was: open.was, vs: [] }); }
    if (old.start !== undefined || old.past.length) {
      const then = open.was === undefined ? is : cut(yes), to = open.was === undefined ? { kept: then.map((_, i) => i), goes: i => i } : since, l = old.start !== undefined ? whole(then, old.past, old.start) : (compare(old.past[0].text, then, old, to ? i => (is[to.kept[i] === undefined ? to.goes(i) : to.kept[i]] || {}).cell : () => undefined) || {}).marks;
      if (!l || (!to && old.past.length)) fold(old.past[0].text, old.past); else if (to) l.forEach(x => {
        if (x.text !== undefined) { marks.push({ ...x, at: to.goes(x.at) }); return; }
        for (let i = x.at, m = null; i < x.to; i++) { const at = to.kept[i]; if (at === undefined) m = null; else if (m && m.to === at) m.to++; else marks.push(m = { at, to: at + 1, v: x.v }); }
      });
    }
    /* of two that went at one place the older goes first */
    return { marks: marks.map((x, i) => ({ x, i })).sort((p, q) => p.x.at - q.x.at || (p.x.text === undefined) - (q.x.text === undefined) || (p.x.text !== undefined && isOk(q.x.v) - isOk(p.x.v)) || p.i - q.i).map(m => m.x), folds };
  }
  const folded = f => tag(before(f.was, f.v), f.vs);
  /* Marks the words of an element. `same`: the word of the kit for where no word is another one. */
  function followed(root, story, put, same) {
    const now = words(root), list = now.list, end = list.length ? list[list.length - 1].end : 0; celled(root, now); const { marks, folds } = marksOf(list, now.text, story);
    folds.forEach(f => put(folded(f)));
    wrap(now.spots, marks.map(x => x.text !== undefined ? { at: list[x.at] ? list[x.at].at : end, gone: x.text, v: x.v } : { at: list[x.at].at, end: list[x.to - 1].end, v: x.v }), put);
    if (same && !marks.length && !folds.length) put(tag(own('p', 'bf-told', T(same)), versionsOf(story)));
  }
  /* The changed words of an entry and a few beside them, as one line, and how many words that is. Null when nobody knows what it said before. */
  const AROUND = 9;
  function brief(id, was, at) {
    const now = bare(ITEMS[id].text), l = V && storyOf(id, at); if (l && changes(l)) return briefly(now, l); if (!was) return null; was = bare(was);
    if (flat(was) === flat(now)) return { n: 0, kids: [el('p', '', T('entryDetails'))] };
    const a = cut(was), b = cut(now), got = differ(a.map(x => x.w), b.map(x => x.w)), runs = got && calm(got);
    if (!runs) return { n: b.length, kids: [el('p', '', now), before(was)] };
    return inShort(now, b, runs.flatMap(r => [r.end > r.old && { at: r.from, to: r.from, text: was.slice(a[r.old].at, a[r.end - 1].end) }, r.to > r.from && { at: r.from, to: r.to }]).filter(Boolean), runs.reduce((n, r) => n + size(r), 0));
  }
  function briefly(now, story) {
    const b = cut(now), { marks, folds } = marksOf(b, now, story);
    if (folds.length) { const p = el('div', '', now); followed(p, story, () => {}); return { n: b.length, kids: [p, ...folds.map(folded)] }; }
    return marks.length ? inShort(now, b, marks.map(x => x.text !== undefined ? { ...x, to: x.at } : x), marks.reduce((n, x) => n + (x.text !== undefined ? cut(x.text).length : x.to - x.at), 0)) : { n: 0, kids: [el('p', '', T('entryDetails'))] };
  }
  /* `l`: the marks in their order, [at, to) for new words, and words that are gone with their `text`. `n`: how many words these are */
  function inShort(now, b, l, n) {
    const p = el('p'), put = (...k) => p.append(...k); let at = 0;
    const same = (to, last) => {
      const from = at ? b[at - 1].end : 0, end = last ? now.length : b[to] ? b[to].at : now.length, right = last ? 0 : AROUND; n += Math.min(to - at, AROUND + right);
      if (to - at <= AROUND + right + 1) put(now.slice(from, end)); else put(now.slice(from, b[at + AROUND - 1].end), ' \u2026 ', right ? now.slice(b[to - right].at, end) : '');
    };
    l.forEach((x, i) => {
      if (!i || x.at > at) same(x.at, false); else if (at && l[i - 1].text === undefined) put(now.slice(b[at - 1].end, b[at] ? b[at].at : now.length));
      put(x.text !== undefined ? fit(gone(x.text, x.v), x.text, x.at ? now[(b[x.at] ? b[x.at].at : now.length) - 1] : '', b[x.at] && now[b[x.at].at]) : fresh(now.slice(b[x.at].at, b[x.to - 1].end), x.v));
      at = x.to;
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
  $$('[data-item]').forEach(e => e.dataset.item.split(/\s+/).filter(Boolean).forEach(id => { const x = entry(id, { at: (p => p && p.dataset.point)(e.closest('[data-point]')) }); x.dataset.entry = id; e.append(x); }));
  $$('[data-point]').forEach(e => {
    const id = e.dataset.point; if (P[id] || !(id in D.points)) return;
    const ties = ['promise', 'question', 'item'].flatMap(k => [e, ...$$('[data-' + k + ']', e)].flatMap(x => (x.dataset[k] || '').split(/\s+/))).filter(x => ITEMS[x]);
    const head = e.querySelector('h1, h2, h3, h4, h5, h6'), w = words(e), text = w.text, cells = cellsOf(e, w);
    if (!e.id && !document.getElementById(id)) e.id = id;
    P[id] = { id, el: e, h: D.points[id], ties: [...new Set(ties)], text, cells, shut: [], below: [], title: e.dataset.title || clip(head && words(head).text || text) || id }; IDS.push(id);
  });
  /* Something about a point that is no word of it stands above its row, else at its end, or right after it where nothing may stand inside. */
  const atEnd = (p, n) => { if (p.el.matches('tr') && p.el.cells.length) p.el.cells[p.el.cells.length - 1].append(n); else if (p.el.matches('p, h1, h2, h3, h4, h5, h6, table, ul, ol, dl')) p.el.after(n); else p.el.append(n); };
  function below(p, n) { p.below.push(n); if (p.acts) p.acts.before(n); else atEnd(p, n); }
  /* Whether a reader finds `e` in the point `root`: no style hides it there. Only styles are asked, so what a closed fold holds is found like what stands in the open. */
  function findable(e, root) {
    const of = getComputedStyle(e); if (of.visibility !== 'visible' || parseFloat(of.fontSize) < 1) return false;
    for (let x = e; x && x !== root.parentElement; x = x.parentElement) {
      const s = getComputedStyle(x), small = v => parseFloat(v) < 2; if (x === root) return +s.opacity > 0;
      if (s.display === 'none' || +s.opacity === 0 || s.contentVisibility === 'hidden') return false;
      if (s.overflow !== 'visible' && [s.height, s.width, s.maxHeight, s.maxWidth].some(small)) return false;
      if (s.position !== 'static' && [s.left, s.top, s.right, s.bottom].some(v => parseFloat(v) < -900)) return false;
    }
    return true;
  }
  /* `went` of a point without the promises whose entry stands in it, where the reader finds it, and says that they are gone: that entry holds the words that they had, and they stand there once. */
  const wentOf = (p, went) => { const told = $$('[data-entry]', p.el).filter(x => x.dataset.entry in (D.removed || {}) && findable(x, p.el)).map(x => D.removed[x.dataset.entry]); return (went || []).filter(([i]) => !told.includes(i)); };
  /* What differs in a point, as { text, came, went, moved, drawn, was }: its words before, when they were others, the entries that it newly rests on, those that it
     no longer does with what they said, those that say something else now, whether something without words changed, and what each entry said. */
  const sinceYes = p => { const y = Y.points[p.id]; return y ? { came: [], went: [], moved: [], ...y, was: Y.entries } : null; };
  function sinceLook(p, l) {
    heldCells(l); const had = lastOf(l), was = Object.create(null), d = { text: !l.text || l.text === p.text ? undefined : l.text, came: [], went: [], moved: [], was };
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
  const byLook = id => !V && (!D.yes || Y.new.includes(id));
  function explain(p, d) {
    const inStep = (k, i) => { const s = V && stepsOf(p).filter(x => ((x.points[p.id] || {})[k] || []).some(y => (Array.isArray(y) ? y[0] : y) === i)).pop(); return s ? s.v : undefined; };
    const open = $$('[data-entry]', p.el), shown = i => open.some(x => x.dataset.entry === i), put = n => below(p, n);
    if (d.text !== undefined && (!V || byHand.has(p.id))) {
      const past = V ? storyOfPoint(p.id).open.past : [];
      if (past.length) colour(p.el, d.text, put, was => folded({ was, v: past[0].v, vs: past.map(x => x.v) })); else colour(p.el, d.text, put);
    }
    if (byLook(p.id)) open.forEach(x => { const i = x.dataset.entry; if (d.moved.includes(i) && d.was[i] && !(i in Y.entries)) against(x.querySelector('.bf-entry-text'), d.was[i]); });
    const put2 = (n, test) => put(V ? tag(n, stepsOf(p).filter(s => !isOk(s.v) && test(s.points[p.id])).map(s => s.v)) : n);
    if (d.drawn) put2(own('p', 'bf-told', T('pointChanged')), c => c.drawn);
    /* an entry that the point shows in the open is marked there. `near`: a button of the point opens its exact words. `fix`: the judge called its edit one */
    const opened = new Set([p.el, ...$$('[data-promise]', p.el)].filter(e => !e.closest('del')).flatMap(e => (e.dataset.promise || '').split(/\s+/))), row = () => !byLook(p.id) || [p.el, ...$$('[data-promise]', p.el)].some(x => x.dataset.promise && !x.matches('button'));
    const bits = [...d.moved.filter(i => !shown(i)).map(i => ({ ...brief(i, d.was[i], p.id), near: opened.has(i), fix: Y.fixes.includes(i) })),
      ...d.came.filter(i => !shown(i) && !d.moved.includes(i)).map(i => ({ n: cut(ITEMS[i].text).length, kids: [el('p', '', fresh(bare(ITEMS[i].text), inStep('came', i)))], near: opened.has(i) })),
      ...wentOf(p, d.went).map(([i, t]) => ({ ...(t && { n: cut(t).length, kids: [el('p', '', gone(bare(t), inStep('went', i)))] }), near: row() }))];
    const line = (k, l = []) => put2(own('div', 'bf-told', el('p', '', T(k)), ...l.flatMap(b => b.kids)), rested), known = bits.filter(b => b.kids), far = known.filter(b => !b.near);
    /* with versions the state says that the exact words changed, and no line does. Only what no button of the point opens stands here */
    if (V) { const l = far.filter(b => !b.fix); if (l.length) line('alsoRests', l); return; }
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
  /* ---- the same by version. Whether and when a point changed stands in its hashes, and here are the steps from one version to the next that it changed in, since it last came. */
  const rested = c => !!(c.moved || c.came || c.went), stepsOf = p => stepsAt(p.id);
  function versioned(p) {
    const steps = stepsOf(p), story = storyOfPoint(p.id), put = n => below(p, n);
    p.diff = sinceYes(p);
    if (!byHand.has(p.id) && changes(story)) followed(p.el, story, put);
    if (p.diff) explain(p, p.diff);
    /* Of a version that `explain` does not tell of, an approved one or one after the version in which the point came, a line says what its words cannot show. */
    const rest = steps.filter(s => !p.diff || isOk(s.v)).map(s => ({ v: s.v, c: s.points[p.id] })), of = test => rest.filter(({ c }) => test(c)).map(x => x.v), drawn = of(c => c.drawn);
    if (drawn.length) put(tag(own('p', 'bf-told', T('pointChanged')), drawn));
    if (byHand.has(p.id)) branded(p, story.open.past);
  }
  /* The marks that the writer made by hand take the version of their words. Where these came with several, or with none that is known, it is the last one that changed the point. */
  const brand = (e, v) => { tag(e, v); const s = e.querySelector(':scope > .bf-sr'); if (s) s.replaceWith(spoken(e.localName === 'ins' ? 'markNew' : 'markGone', v)); };
  function branded(p, past) {
    const now = words(p.el), t = past.length ? trace(past, now.list) : null, last = t ? t.last : STEPS.length ? bornIn(p.id) : V.n, one = l => { const s = [...new Set(l)]; return s.length === 1 ? s[0] : last; };
    if (last === undefined) return;
    now.fresh.forEach(f => brand(f.el, one(t ? now.list.map((x, i) => x.at >= f.at && x.end <= f.end ? t.came[i] : undefined).filter(v => v !== undefined) : [])));
    $$('del', p.el).filter(e => !e.closest('[data-bf]')).forEach(e => { const w = cut(words(e).text.replace(/\s+/g, ' ')).map(x => x.w); brand(e, one(t ? t.lost.filter(x => { const l = cut(x.text).map(y => y.w); return holds(l, w) || holds(w, l); }).map(x => x.v) : [])); });
  }
  const texts = p => { const o = {}; p.ties.forEach(i => { o[i] = { h: ITEMS[i].h, s: ITEMS[i].text }; }); return JSON.stringify(o); };
  const saw = p => ({ h: p.h, text: p.text, cells: p.cells, of: texts(p) });

  /* What the store holds is data from outside: only known fields of the known kinds are taken. */
  const taken = (texts, flags) => v => { const o = {}; if (v && typeof v === 'object') { texts.forEach(k => { if (typeof v[k] === 'string') o[k] = v[k]; }); flags.forEach(k => { if (typeof v[k] === 'boolean') o[k] = v[k]; }); } return o; };
  const READ = ['read_h', 'read_text', 'read_cells', 'read_of', 'was_h', 'was_text', 'was_cells', 'was_of', 'read_at'], NOTE = ['note', 'note_h', 'note_sent', 'note_at'], SEEN = ['h', 'text', 'cells', 'of', 'was_h', 'was_text', 'was_cells', 'was_of', 'title', 'build', 'was_build', 'seen_at'];
  const drawn = Object.create(null); let ready = false; const known = id => id in P;
  const marks = bfStore({ key: 'bf-article-' + D.key, name: 'marks', known, clean: taken(READ.concat(NOTE, 'title'), ['read', 'note_done']), kinds: { read: ['read', ...READ], note: ['note_done', ...NOTE] }, paint: () => ready && paint(), status: () => ready && status() });
  const opened = bfStore({ key: 'bf-article-' + D.key + '-opened', name: 'opened', known, clean: taken(SEEN, ['fresh']), kinds: { seen: ['fresh', ...SEEN] }, paint: () => ready && visit(), status: () => ready && status() });
  /* What the reader chose to see is kept for them on this page, one document for all of it. */
  const ALL = 'shown', view = bfStore({ key: 'bf-article-' + D.key + '-view', name: 'view', known: id => id === ALL, clean: taken(['all_at', 'v_on', 'v_off', 'v_at'], ['all']), kinds: { all: ['all', 'all_at'], v: ['v_on', 'v_off', 'v_at'] }, paint: () => ready && paint(), status: () => ready && status() });
  const settled = s => s.synced || s.mode === 'local';

  /* Once for each version: what the point said in the version opened before this one goes to was_*, and what it says now takes its place. */
  let visited = false;
  function visit() {
    if (!visited && settled(opened.state())) {
      visited = true;
      const before = IDS.map(id => opened.M[id]).concat(Object.values(opened.rest)).filter(o => o && o.build && o.build !== D.build).sort((a, b) => a.seen_at < b.seen_at ? 1 : -1)[0];
      IDS.forEach(id => {
        const p = P[id], o = opened.M[id]; if (o && o.build === D.build) return;
        const s = saw(p), w = o && o.h ? { was_h: o.h, was_text: o.text || '', was_cells: o.cells || '', was_of: o.of || '' } : { was_h: '', was_text: '', was_cells: '', was_of: '' };
        opened.change(id, Object.assign(s, w, { title: p.title, build: D.build, was_build: before ? before.build : '', fresh: !o && !!before, seen_at: now() }));
      });
    }
    paint();
  }
  /* The words the reader last looked at: those they marked as read, before a mark that they took back, or else the version opened before this one. */
  function last(id) {
    const m = marks.M[id] || {}, o = opened.M[id] || {}, pick = (x, k) => x[k + '_h'] ? { h: x[k + '_h'], text: x[k + '_text'] || '', cells: x[k + '_cells'] || '', of: x[k + '_of'] || '' } : null;
    return m.read === true ? pick(m, 'read') : m.read === false ? pick(m, 'was') || pick(m, 'read') : o.build === D.build ? pick(o, 'was') : null;
  }
  /* What stands as it was at the last yes counts as seen. That is a rule of showing: no read mark is written. */
  const approved = unchanged;
  const marked = id => { const m = marks.M[id] || {}; return m.read === true && m.read_h === P[id].h; };
  const differs = id => { const m = marks.M[id] || {}, l = last(id); return m.read === true || (D.yes ? !Y.new.includes(id) : !!l && l.h !== P[id].h); };
  const stateOf = id => marked(id) || approved(id) ? 'read' : differs(id) ? 'changed' : 'unread';
  /* "again" when what the reader marked as read was a change already */
  const again = id => { const m = marks.M[id] || {}; return m.read === true && (D.yes ? m.read_h !== Y.had[id] : !!m.was_h); };
  const saysState = id => V ? factsOf(id) : plainState(id);
  /* How a point stands, with each version since the last yes that changed it, or for an approved point each one before. From the hashes, so it holds also where the words cannot show it. */
  function factsOf(id) {
    const st = stateOf(id), ok = approved(id), l = stepsOf(P[id]).filter(s => isOk(s.v) === ok), c = s => s.points[id], came = bornIn(id), out = [];
    const last = l.length ? l[l.length - 1].v : undefined, fact = (k, vs) => { vs = [...new Set(vs)]; if (vs.includes(0)) out.push([...split(inV(k, 0), inV('versionSmall', 0), 0)]); vs = vs.filter(Boolean); if (vs.length) out.push(pieces(k + 'In', vs)); };
    if (ok) out.push([T(Y.corrected.includes(id) ? 'stateCorrected' : l.length || (came !== undefined && isOk(came)) ? 'stateApprovedThen' : 'stateApproved')]); else if (st === 'changed' && again(id)) out.push([T('stateAgain')]); else if (st === 'unread' && (came === undefined || isOk(came))) out.push([T('stateUnread')]);
    if (came !== undefined && isOk(came) === ok) fact('stateNew', [came]);
    /* the exact words are said once: that they changed too, or with which other versions, or that nothing else did */
    const own = l.filter(s => c(s).text !== undefined || c(s).drawn).map(s => s.v), exact = l.filter(s => rested(c(s))).map(s => s.v), too = exact.length > 0 && exact.every(v => own.includes(v));
    if (own.length) { fact('stateChanged', own); if (too) out.push([...out.pop(), T('stateExactToo')]); else if (exact.length && !exact.includes(0)) out.push([...out.pop(), ...pieces('stateExactAlso', [...new Set(exact)])]); else if (exact.length) fact('stateExact', exact); } else fact('stateExact', exact);
    if (!out.length) out.push([marked(id) && P[id].reads.length ? '' : plainState(id)]);
    return out.flatMap((x, i) => i ? ['. ', ...x] : x);
  }
  const split = (text, part, v) => { const at = text.indexOf(part); return at < 0 ? [text] : [text.slice(0, at), ver(v, part), text.slice(at + part.length)]; };
  /* "Changed in version 3", or "Changed in versions 2 and 3", each number in the look of its version */
  const pieces = (k, l) => { const [a, z = ''] = T(k).split('{versions}'); return l.length === 1 ? [a, ver(l[0], T('versionSmall', { n: l[0] })), z] : [a, T('versionsSmall') + ' ', ...l.flatMap((v, i) => [i && (i === l.length - 1 ? ' ' + T('and') + ' ' : ', '), ver(v, String(v))]), z].filter(x => x !== 0); };
  const plainState = id => ({ read: () => marked(id) ? (P[id].reads.length ? '' : T('stateRead')) : T(Y.corrected.includes(id) ? 'stateCorrected' : 'stateApproved'), changed: () => T(again(id) ? 'stateAgain' : 'stateChanged'), unread: () => T(Y.new.includes(id) ? 'stateNew' : 'stateUnread') })[stateOf(id)]();
  function setRead(id, on) {
    const p = P[id], s = saw(p), l = last(id), w = l && l.h !== p.h ? l : { h: '', text: '', cells: '', of: '' };
    marks.change(id, on ? { read: true, read_h: s.h, read_text: s.text, read_cells: s.cells, read_of: s.of, was_h: w.h, was_text: w.text, was_cells: w.cells, was_of: w.of, title: p.title, read_at: now() } : { read: false, read_at: now() });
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
  /* one that came or changed with an approved version which the reader switched on is shown */
  const withOld = id => STEPS.some(s => isOk(s.v) && isOn(s.v) && (id in s.points || s.new.includes(id)));
  const canHide = id => only() && stateOf(id) === 'read' && !withOld(id) && !stay.has(id) && !unfinished(id) && !writing.has(id) && !typing(id) && !waiting(id);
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
      const d = (p && p.diff) || {}, yes = D.yes && !(p && p.diff && byLook(p.id)), was = yes ? Y.entries : d.was || {}, moved = ids.filter(i => ITEMS[i] && (yes ? i in was : (d.moved || []).includes(i))), came = (d.came || []).filter(i => ids.includes(i) && !moved.includes(i)), went = whole ? wentOf(p, d.went) : [];
      const text = () => [...ids.map(i => entry(i, { marks: false })), ids.some(i => ITEMS[i] && ITEMS[i].approve) ? el('p', '', T('wordsCount')) : ''];
      const bits = V ? versionBits(ids, p, whole) : [...moved.map(i => [i, brief(i, was[i])]).filter(x => x[1]).map(([i, x]) => el('div', 'bf-bit', named(i), ...x.kids)), ...came.map(i => el('div', 'bf-bit', named(i), el('p', '', fresh(bare(ITEMS[i].text))))),
        ...went.filter(x => x[1]).map(([i, t]) => el('div', 'bf-bit', named(i), el('p', '', gone(bare(t)))))];
      box.replaceChildren(...(bits.length ? [...bits, ids.length ? late(T('wordsWhole'), text) : ''] : text()), button(T('wordsClose'), () => { turn(false); b.focus(); })); hush(box); drawnFor = key();
    };
    const key = () => V ? LEGEND.filter(isOn).join() : p && p.diff ? drawn[p.id] || 'yes' : ''; let drawnFor = '';
    const turn = on => { if (on) fill(); box.hidden = !on; b.setAttribute('aria-expanded', String(on)); };
    box.hidden = true; b.setAttribute('aria-expanded', 'false'); b.addEventListener('click', () => turn(box.hidden));
    return () => { if (!box.hidden && drawnFor !== key()) fill(); };
  }

  /* what the versions that are switched on changed in the exact words: an entry that says something else, one that the point newly rests on, and one that it no longer does */
  function versionBits(ids, p, whole) {
    const on = (p ? stepsOf(p) : []).filter(s => isOn(s.v)), bit = (i, kids) => el('div', 'bf-bit', named(i), ...kids), moved = ids.filter(i => ITEMS[i] && versionsOf(storyOf(i, p && p.id)).some(isOn));
    return [...moved.map(i => bit(i, brief(i, '', p && p.id).kids)), ...on.flatMap(s => (s.points[p.id].came || []).filter(i => ids.includes(i) && !moved.includes(i)).map(i => bit(i, [el('p', '', fresh(bare(ITEMS[i].text), s.v))]))),
      ...(whole ? on.flatMap(s => wentOf(p, s.points[p.id].went).filter(([i, t]) => t && !ids.includes(i)).map(([i, t]) => bit(i, [el('p', '', gone(bare(t), s.v))]))) : [])];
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
    const ids = [...new Set([p.el, ...$$('[data-promise]', p.el)].filter(e => !e.matches('button') && !e.closest('del')).flatMap(e => (e.dataset.promise || '').split(/\s+/).filter(Boolean)))], went = wentOf(p, V ? stepsOf(p).flatMap(s => s.points[p.id].went || []) : D.yes && Y.points[p.id] && Y.points[p.id].went);
    if (!ids.length && !went.length) return;
    const box = own('div', 'bf-words'), b = button(T('words'), () => {}, 'bf-open'); b.setAttribute('aria-label', T('words') + ': ' + ids.concat(went.map(x => x[0])).join(', '));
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
  if (V) IDS.forEach(id => versioned(P[id])); else if (D.yes) IDS.forEach(id => { const p = P[id]; p.diff = sinceYes(p); if (p.diff) explain(p, p.diff); });

  /* the version in which a decision came, behind its sentence in the writer's list */
  const DECIDED = V ? $$('[data-version]').filter(e => DAYS.has(+e.dataset.version)).map(e => ({ e, v: +e.dataset.version, settled: (V.settled || []).includes(words(e).text) })) : [];
  DECIDED.forEach(({ e, v }) => e.append(' ', ver(v, inV('version', v))));
  /* the versions that changed something, each with its switch */
  const LEGEND = V ? [...new Set([...STEPS.filter(s => s.new.length || s.gone.length || Object.keys(s.points).length).map(s => s.v), ...$$('[data-v]').flatMap(e => e.dataset.v.split(' ').map(Number))])].sort((a, b) => a - b) : [];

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
  const changed = () => LEGEND.length > 0 || $$(MARKS).some(e => !e.closest('.bf-key'));
  /* with versions this one switch turns all of them off, and on again those since the last yes, or all where there is none since */
  const allVersions = () => { if (LEGEND.some(isOn)) return turnVersions(LEGEND, false); const open = LEGEND.filter(v => !isOk(v)); turnVersions(open.length ? open : LEGEND, true); };
  place('changes', s => { const b = button(T('changes'), () => { if (LEGEND.length) return allVersions(); ROOT.dataset.changes = ROOT.dataset.changes === 'off' ? 'on' : 'off'; bars(); }); s.append(b); return () => { show(b, changed()); b.setAttribute('aria-pressed', String(ROOT.dataset.changes !== 'off')); }; });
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
  /* The same with versions: each in its look, with the day on which it was shown, and a switch for its marks. It is made once, so that the keyboard stays on the switch. */
  const legend = () => {
    const l = LEGEND.map(v => ({ v, b: button('', () => turnVersions([v], !isOn(v)), 'bf-switch') })), line = T('legendKey').split(/(\{new\}|\{gone\})/).map(x => x === '{new}' ? el('ins', '', T('legendNew')) : x === '{gone}' ? el('del', '', T('legendGone')) : x);
    l.forEach(({ v, b }) => { const s = el('span', 'bf-ver', inV('legend', v) + (v && day(v) ? ', ' + day(v) : '')); s.classList.add(look(v)); b.append(s, isOk(v) ? ', ' + T('versionApproved') : ''); });
    const box = own('div', 'bf-key bf-legend', el('div', 'bf-switches', el('span', '', T('legend')), ...l.map(x => x.b)), el('div', 'bf-look', ...line)); box.setAttribute('role', 'group'); box.setAttribute('aria-label', T('versions'));
    ups.push(() => l.forEach(({ v, b }) => b.setAttribute('aria-pressed', String(isOn(v))))); return box;
  };
  if (LEGEND.length) {
    const at = slots('key'), h = document.querySelector('h1'), over = h && h.closest('[data-point], [data-part]'), box = legend();
    if (at.length) at.forEach((s, i) => s.append(i ? legend() : box)); else if (slots('news').length) slots('news')[0].after(box); else if (over) over.before(box); else if (h) h.after(box); else document.body.prepend(box);
  }
  /* The list of decisions follows the switches: those of a version that is off are one line below the list, which shows them there. The heading counts what is shown. */
  DECIDED.forEach(d => { d.list = d.e.parentElement; });
  [...new Set(DECIDED.map(d => d.list))].forEach(list => {
    const mine = DECIDED.filter(d => d.list === list); let last = list.matches('ol, ul') ? list : mine[mine.length - 1].e; if (last.matches('tr')) last = last.closest('table');
    [...new Set(mine.map(d => d.v))].sort((a, b) => a - b).reverse().forEach(v => {
      /* Only one that stood on the approved article with these words is an approved one. Any other stays, and so does one that a version which is on changed. */
      const l = mine.filter(d => d.v === v && (!isOk(v) || d.settled)); if (!l.length) return;
      const marked = d => $$('ins[data-v], del[data-v]', d.e).some(x => x.dataset.v.split(' ').some(n => isOn(+n))), said = own('span'), line = own('p', 'bf-gap', said, ' '), act = button('', () => { l.forEach(d => { d.open = !d.open; }); paint(); }, 'bf-link'); line.append(act); last.after(line); last = line;
      ups.push(() => { const off = !isOn(v), folded = l.filter(d => !marked(d)), open = folded.some(d => d.open); l.forEach(d => show(d.e, !off || open || !folded.includes(d))); show(line, off && folded.length); say(said, N(isOk(v) ? 'decisionsApproved' : 'decisionsOff', folded.length).split('{v}').join(v)); say(act, T(open ? 'gapHide' : 'gapShow')); act.setAttribute('aria-expanded', String(open)); });
    });
  });
  place('decisions', s => { const n = own('span'), near = s.closest('[data-point], [data-part]'), l = DECIDED.filter(d => !near || near.contains(d.e)); s.append(n); return () => say(n, N('decisions', l.filter(d => !d.e.hidden).length)); });
  const anyMark = () => $$('ins, del').some(e => !e.closest('.bf-key'));
  if (!LEGEND.length) place('key', s => () => s.replaceChildren(...(anyMark() ? [key()] : [])));
  const links = (ids, said = () => []) => ids.flatMap((id, i) => { const a = el('a', '', P[id].title); a.href = '#' + encodeURIComponent(P[id].el.id || id); return [i && ', ', a, ...said(id)].filter(Boolean); });
  /* behind a name its version, where there is more than one since the yes */
  const behind = v => v === undefined || LEGEND.filter(x => !isOk(x)).length < 2 ? [] : [' (', ver(v, inV('versionSmall', v)), ')'];
  const lastIn = id => { if (Y.new.includes(id)) return bornIn(id); const l = stepsOf(P[id]).filter(s => !isOk(s.v)); return l.length ? l[l.length - 1].v : bornIn(id); };
  const goneIn = test => STEPS.filter(s => test(s.v)).flatMap(s => s.gone.filter(([id]) => !(id in P)).map(([, title]) => [title, s.v]));
  const names = l => l.flatMap(([title, v], i) => [i && ', ', title, ...behind(v)].filter(Boolean));
  const newsLine = (k, kids, more) => own('p', '', el('strong', '', T(k, more) + ': '), ...kids);
  /* what an approved version brought, once the reader switches it on, and what is gone since a version while there is no yes */
  const oldNews = () => LEGEND.filter(v => isOk(v) && isOn(v)).flatMap(v => { const ids = IDS.filter(id => STEPS.some(s => s.v === v && (id in s.points || s.new.includes(id)))), g = goneIn(x => x === v); return [ids.length && newsLine('newsCame', links(ids), { n: v }), g.length && newsLine('newsWent', [g.map(x => x[0]).join(', ')], { n: v })].filter(Boolean); });
  const goneNews = () => { const l = goneIn(v => !isOk(v)).filter(([t]) => !D.added || !D.added.gone.includes(t)); return l.length ? [newsLine(D.yes ? 'newsYesGone' : 'newsWentAll', names(l))] : []; };
  /* there was a yes, and nothing to compare this page with */
  const noCompare = ['noArticle', 'noManifest'].includes(D.noCompare) ? T(D.noCompare) : '';
  place('news', s => { s.classList.add('bf-news'); return () => {
    const yes = !D.yes && V ? [] : IDS.filter(id => !Y.new.includes(id) && (id in Y.points || byHand.has(id))), look = D.yes ? [] : IDS.filter(id => stateOf(id) === 'changed' && !byHand.has(id)), fresh = D.yes ? [] : IDS.filter(id => { const o = opened.M[id]; return o && o.fresh && o.build === D.build && stateOf(id) !== 'read'; });
    const before = IDS.map(id => opened.M[id]).filter(o => o && o.build === D.build).map(o => o.was_build).find(Boolean), gone = before && !D.yes && !V ? Object.values(opened.rest).filter(o => o && o.build === before && typeof o.title === 'string') : [];
    const line = (k, kids) => own('p', '', el('strong', '', T(k) + ': '), ...kids);
    s.replaceChildren(...[look.length && line('newsLook', links(look)), fresh.length && line('newsNew', links(fresh)), gone.length && line('newsGone', [gone.map(o => o.title).join(', ')]), yes.length && line('newsYes', links(yes, id => behind(lastIn(id)))), D.yes && Y.new.length && line('newsYesNew', links(Y.new.filter(id => id in P), id => behind(lastIn(id)))), ...(V ? [...goneNews(), ...oldNews()] : [Y.gone.length && line('newsYesGone', [Y.gone.join(', ')])]), noCompare && own('p', '', noCompare)].filter(Boolean));
    if (!LEGEND.length && s.children.length && anyMark() && !slots('key').length) s.append(key());
  }; });
  /* A point that is gone is named near the top, and so is that nothing can be compared, also where the article has no place for the news. */
  if (((V ? STEPS.some(s => s.gone.length) : Y.gone.length) || noCompare) && !slots('news').length) {
    const h = document.querySelector('h1'), over = h && h.closest('[data-point], [data-part]'), n = V ? own('div', 'bf-news', noCompare && own('p', '', noCompare), own('div')) : noCompare ? own('p', 'bf-news', noCompare) : own('p', 'bf-news', el('strong', '', T('newsYesGone') + ': '), Y.gone.join(', '));
    if (V) ups.push(() => n.lastChild.replaceChildren(...goneNews(), ...oldNews().filter(x => !x.querySelector('a'))));
    if (over) over.before(n); else if (h) h.after(n); else document.body.prepend(n);
  }
  /* the line of an article that was built with --added, right under the first heading and where the buttons stood */
  const addedLine = () => own('p', 'bf-news', T(Y.new.length ? 'added' : 'addedChanged', { day: dayOf(D.added.at), n: D.added.n }));
  if (D.added) {
    const h = document.querySelector('h1'), over = h && h.closest('[data-point], [data-part]'), c = D.added.changed.filter(id => id in P), g = D.added.gone;
    const n = own('div', 'bf-news', addedLine(), c.length && newsLine('addedPoints', links(c)), g.length && newsLine('addedGone', [g.join(', ')]));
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
    /* The one message that is taken from an example is the first of its frame. example.js sends it before any script of the example runs: the ends of two channels. No script
       there can reach the first, over which it says that the reader really pressed in the example: a press of the mouse, or a tap. A finger that only scrolls says nothing.
       It also says that the focus left the example, and whether with Tab, and the kit asks over the
       second for the focus to go back to where they were in there. A script can get hold of that one, so nothing is heard from it. A frame that loads again is not heard either. */
    addEventListener('message', e => {
      if (!isTheirs(e.source)) return;
      e.stopImmediatePropagation(); const f = tries.find(x => x.contentWindow === e.source); if (!f || met.has(f)) return;
      met.add(f); const [port, ask] = e.data === 'bf-press' ? e.ports : []; if (ask) { tells.set(f, ask); port.onmessage = m => [pressed, tabbed, left, lost][m.data - 1](f); }
    }, true);
    /* An example can call the focus to itself while the reader types. While the focus is in a field that takes text, or in another example, an example is watched (shut): when it
       gets the focus without a press of the reader or Tab, the focus goes back to where they were. To point at it or to scroll over it opens nothing.
       While they are in a field of the page, a watched one is also inert, because a browser gives the focus to an inert one less easily. But a press that begins on an inert
       frame is lost, and nothing in it answers the pointer. So it is not inert under a mouse, and for a finger only while they type and for a moment after. While they are in
       another example none is inert, so that Tab leads on into the next, and because the page is not told when an inert one gets the focus. A screen reader can find it, but the
       focus that it sets there without a press or Tab goes back like one that a script took. One that took the focus without a press stays
       inert from then on while they are in a field, and the first press on it only leaves the field. */
    let field = null, finger = matchMedia('(pointer: coarse)').matches, typing = false, near = null, inside = null, watch, rests;
    const met = new Set(), shut = new Set(), tells = new Map(), caught = new Map(), words = new Map();
    const set = (f, is) => { if (is) shut.add(f); else shut.delete(f); f.inert = is && !inside && !((finger || near === f) && !typing && tells.has(f) && !caught.has(f)); };
    const close = is => tries.forEach(f => set(f, is));
    const again = () => shut.forEach(f => set(f, true)), rest = () => { clearTimeout(rests); typing = false; again(); };
    const types = () => { words.clear(); typing = true; clearTimeout(rests); rests = setTimeout(rest, 400); close(true); };
    /* The word of a press and the focus that follows it come in either order, and the focus may have been given back already. The word alone opens nothing,
       counts for one focus, and ends when the reader comes back to the page. */
    const soon = (m, f) => performance.now() - m.get(f) < 500;
    const pressed = f => { if (f === inside) return; words.set(f, performance.now()); if (soon(caught, f)) { caught.delete(f); give(f); } };
    /* Where one example took the focus from another, the browser forgets the place in there, and tells this page nothing of the next one when this page gives the focus back.
       So the example does it itself. The browser refuses that to one in which they did not press or type yet, and then this page does it. */
    let asked = 0;
    const give = e => { if (!tells.has(e) || asked) { e.blur(); e.focus({ preventScroll: true }); } if (tells.has(e)) { asked += 1; tells.get(e).postMessage(1); } };
    /* The focus left an example. When this page still takes it to be there after a moment, and the reader is in no other window, the example says whether it has it. */
    const still = f => f === inside && f === document.activeElement && document.hasFocus() && !tries.some(x => soon(words, x));
    const left = f => setTimeout(() => { if (still(f)) tells.get(f).postMessage(2); }, 8), lost = f => { if (still(f)) { asked = 1; give(f); } };
    /* out of this one with Tab, and so perhaps into another */
    const tabbed = f => { if (f === inside) tries.forEach(pressed); };
    /* Only the one they went into is open. The page hears of no event when the focus goes from one frame to another, so it looks, as long as they are in one. */
    const enter = f => { inside = f; words.clear(); tries.forEach(x => set(x, x !== f)); clearInterval(watch); watch = setInterval(look, 20); };
    const look = () => {
      const f = document.activeElement;
      if (!tries.includes(f)) { clearInterval(watch); if (inside) { inside = field = null; close(false); } return; }
      if (f === inside) { asked = 0; return; }
      if (!shut.has(f) || !(inside || field) || soon(words, f)) return enter(f);
      if (!caught.has(f)) caught.set(f, performance.now());
      set(f, true); give(inside || field);
    };
    addEventListener('pointerdown', e => { finger = e.pointerType !== 'mouse'; }, true);
    letIn = (f, s) => {
      s.addEventListener('pointermove', e => { if (e.pointerType === 'touch') return; near = f; rest(); });
      s.addEventListener('pointerleave', () => { if (near === f) near = null; again(); });
      /* a press that an inert example did not get */
      s.addEventListener('click', () => { const at = document.activeElement; if (at && (at === field || at === inside)) at.blur(); });
    };
    const takesText = e => e.isContentEditable || e.matches('textarea, input:not([type=radio], [type=checkbox], [type=button], [type=submit], [type=reset], [type=image], [type=range], [type=color], [type=file])');
    document.addEventListener('focusin', e => { if (tries.includes(e.target)) return; words.clear(); inside = null; field = takesText(e.target) ? e.target : null; close(!!field); });
    document.addEventListener('focusout', () => setTimeout(() => { const at = document.activeElement || document.body; if (!takesText(at) && !tries.includes(at)) close(false); }));
    document.addEventListener('keydown', e => { if (!takesText(e.target)) return; if (e.key !== 'Tab') return types(); close(false); setTimeout(() => { if (field && field === document.activeElement) close(true); }); }, true);
    document.addEventListener('beforeinput', e => { if (takesText(e.target)) types(); }, true);
    addEventListener('blur', () => setTimeout(look));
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
    b.setAttribute('role', 'group'); b.setAttribute('aria-label', T('cautions')); bfTimes(b); s.append(b);
  });

  /* ---- Approve and Reject are made by gate.js, which only a page with a checked gate has. A draft has none. */
  place('gate', s => {
    if (!D.press) { s.append(D.added ? addedLine() : own('p', '', T('gateDraft'))); return null; }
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
      const s = d.querySelector(':scope > summary'), has = !!d.querySelector(':is(ins, del, .bf-told, .bf-before):not([data-off], [data-off] *)') || $$('[data-point]', d).some(e => V ? [bornIn(e.dataset.point)].some(v => v !== undefined && isOn(v)) : Y.new.includes(e.dataset.point)), tag = s && s.querySelector(':scope > .bf-holds');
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
      const said = [saysState(id)].flat(), text = said.map(x => x.textContent ?? x).join(''); p.states.forEach(s => { if (s.textContent !== text) s.replaceChildren(...said.map(x => x.cloneNode ? x.cloneNode(true) : x)); });
      p.reads.forEach(b => b.setAttribute('aria-pressed', String(marked(id)))); p.notes.forEach(f => f());
      if (byLook(id) && (drawn[id] || '') !== k) {
        if (drawn[id]) { p.below.splice(0).forEach(n => n.remove()); if (!byHand.has(id)) plain(p.el); }
        drawn[id] = k; p.diff = l && l.h !== p.h ? sinceLook(p, l) : null; if (p.diff && !byHand.has(id)) explain(p, p.diff);
      }
    });
    Q.forEach(q => { const st = standing(q); q.tag.className = 'bf-tag ' + (st === 'open' ? 'waits' : st); say(q.tag, T(st === 'sent' && (settledBy(q.el) || []).some(i => stand(i).taken) ? 'taken' : st === 'open' ? 'waits' : st === 'picked' ? 'picked' : 'answered')); if (!q.tag.isConnected) (q.el.querySelector('.bf-asked') || q.el).append(q.tag); });
    if (V) ROOT.dataset.changes = !LEGEND.length || LEGEND.some(isOn) ? 'on' : 'off';
    openers.forEach(f => f()); ways.forEach(count); filter(); hush(document); folds(); status();
    document.dispatchEvent(new CustomEvent('bf-kit'));
  }
  /* the ground of the page behind a bar that stays in sight, so that no text shines through it */
  function ground() {
    /* light text stands on a dark ground, whatever the page calls its theme: the colours of the versions are others there */
    if (V && IDS.length) { const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); if (c) { c.fillStyle = getComputedStyle(P[IDS[0]].el).color; c.fillRect(0, 0, 1, 1); const [r, g, b] = c.getImageData(0, 0, 1, 1).data; ROOT.dataset.ground = r * .3 + g * .59 + b * .11 > 127 ? 'dark' : 'light'; } }
    [...slots('bar'), ...(strip ? [strip] : [])].forEach(b => { let e = b.parentElement, c = ''; for (; e; e = e.parentElement) { const x = getComputedStyle(e).backgroundColor; if (x && !/^(transparent|rgba\(.*, 0\))$/.test(x)) { c = x; break; } } if (c) b.style.setProperty('--kit-behind', c); else b.style.removeProperty('--kit-behind'); });
  }

  /* ---- which version a word came or went with, said on a press and when the mouse is over it. A screen reader gets it with the word. */
  if (LEGEND.length) {
    let tip = null, host = null, by = '';
    const hostOf = t => { const e = t && t.closest && !t.closest('[data-bf-ids]') && t.closest('ins[data-v], del[data-v]'); return e && !e.hasAttribute('data-off') ? e : null; }, hide = () => { if (host) { host = null; tip.hidden = true; } };
    const tell = (e, how) => {
      by = how; if (e === host) return; if (!tip) { tip = own('div', 'bf-tell'); tip.setAttribute('role', 'tooltip'); }
      const v = +e.dataset.v; host = e; tip.textContent = inV(e.localName === 'ins' ? 'tipNew' : 'tipGone', v, { day: day(v) }); document.body.append(tip); tip.hidden = false; tip.style.left = tip.style.top = '0px';
      const zero = tip.getBoundingClientRect(), at = e.getClientRects()[0] || e.getBoundingClientRect(), left = Math.max(8, Math.min(at.left, ROOT.clientWidth - zero.width - 8)), above = at.top - zero.height - 6;
      tip.style.left = left - zero.left + 'px'; tip.style.top = (above > 60 ? above : at.bottom + 6) - zero.top + 'px';
    };
    document.addEventListener('pointerover', e => { if (e.pointerType !== 'mouse') return; const h = hostOf(e.target); if (h) tell(h, 'over'); else if (by === 'over') hide(); });
    document.addEventListener('click', e => { const h = hostOf(e.target); if (!h || (h === host && by === 'press')) hide(); else tell(h, 'press'); });
    addEventListener('keydown', e => { if (e.key === 'Escape') hide(); }, true); addEventListener('resize', hide);
  }

  ROOT.dataset.changes = 'on'; if (V) ROOT.dataset.versions = ''; ready = true;
  marks.unsent(); opened.unsent(); view.unsent(); paint(); ground(); here();
  new MutationObserver(() => paint()).observe(document.body, { subtree: true, attributes: true, attributeFilter: ['data-answer'] });
  new MutationObserver(ground).observe(ROOT, { attributes: true, attributeFilter: ['class', 'style', 'data-theme'] });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', ground);
  addEventListener('hashchange', () => { const h = location.hash.slice(1); if (h) go(h); });
  if (location.hash.length > 1 && go(location.hash.slice(1))) { trail.length = 0; bars(); }
  marks.start(); opened.start(); view.start(); if (A) A.start();
  window.bfKit = Object.freeze({ go, state: id => id in P ? stateOf(id) : '' });
}
