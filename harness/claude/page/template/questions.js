/* A question page: groups of questions, one pick or several, and Done, which sends them to Claude. Every word comes from "strings".
   answers.js keeps and sends them. Each answer is stored in the page's database as it is made, so that Claude can read it at any time, and beside that in this browser.
   A published page needs the capabilities "db" and "comments". Without the first, answers stay in this browser; without the second,
   or when sending fails, they can be copied. */
{
  const D = JSON.parse(document.getElementById('dp-data').textContent), S = D.strings;
  const $ = id => document.getElementById(id);
  const T = (k, v) => Object.keys(v || {}).reduce((s, n) => s.split('{' + n + '}').join(String(v[n])), S[k] || '');
  const plain = s => String(s).replace(/`/g, '');
  /* el('p', 'class', child, 'text', ...): text goes in as text, never as HTML */
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids.filter(k => k)); return e; };
  /* text between backticks is shown as code */
  const rich = s => { const p = String(s).split('`'); if (p.length % 2 === 0) { const t = p.pop(); p[p.length - 1] += '`' + t; } return p.map((x, i) => i % 2 ? el('code', '', x) : x); };
  const paras = s => String(s).split('\n').filter(x => x.trim()).map(x => el('p', '', ...rich(x.trim())));
  /* the blocks of a question or an option are made by blocks.js */
  const WORDS = { tree: T('blockTree'), table: T('blockTable'), compare: T('blockCompare'), before: T('blockBefore'), after: T('blockAfter'), lines: S.blockLines, rows: S.blockRows };
  const lbl = k => el('span', 'd-lbl', T(k));
  const Q = [], G = [];

  /* ---------------------------------------------------------------- answering, which answers.js does */
  const CLS = { old: 'qp-old', option: 'opt', other: 'oth', letter: 'okey', text: 'ot', advised: 'prop', shown: 'qp-shown', legend: 'd-lbl', options: 'q-opts', area: 'tx', field: 'qp-field' };
  const A = bfAnswers({ key: 'bf-questions-' + D.key, Q, T, el, rich, named: q => 'q-' + q.id, cls: CLS, on: {
    place: () => $('qp-title'), changed: q => { at(q); paint(); }, paint: () => paint(), say: (s, stay) => say(s, stay), byHand: on => byHand(on),
    saving: s => { const e = $('qp-saved'); if (e.textContent !== s) { e.textContent = s; e.title = s; } }
  } });
  const answer = A.answer;

  /* ---------------------------------------------------------------- one question */
  function draw(q) {
    const n = 'q-' + q.id, box = q.el = el('article', 'qp-q' + (q.follows ? ' qp-follow' : '')); box.id = n;
    const h = el('h3', 'q-title', ...rich(q.text)); h.id = n + '-h';
    box.append(el('div', 'qp-qh', el('span', 'q-id', q.id), h));
    if (q.follows) box.append(el('p', 'q-hint', T('follows', { id: q.follows.question }) + ' ', ...rich(q.follows.option)));
    const c = A.control(q, box, o => o.blocks && bfBlocks(o.blocks, WORDS)); box.append(c.old);
    if (q.context) box.append(el('div', 'qp-part', ...paras(q.context)));
    box.append(...bfBlocks(q.blocks, WORDS));
    if (q.about) box.append(el('p', 'q-hint', T('about') + ' ' + q.about.join(', ')));
    const now = q.now && el('div', 'qp-part', lbl('now'), ...paras(q.now));
    const adv = q.advice && el('div', 'qp-part qp-adv', lbl('advice'), ...paras(q.advice), ...(q.reason ? [lbl('reason'), ...paras(q.reason)] : []));
    if (now || adv) box.append(el('div', 'qp-pair', now, adv));
    box.append(...c.parts);
    return box;
  }

  /* ---------------------------------------------------------------- the whole page */
  function paint() {
    let n = 0; const asked = Q.filter(A.shown);
    Q.forEach(q => {
      const a = A.show(q); if (a.done && asked.includes(q)) n++;
      q.el.classList.toggle('done', a.done);
    });
    G.forEach(g => { const l = g.items.filter(q => asked.includes(q)); g.count.textContent = T('groupCount', { n: l.filter(q => answer(q).done).length, all: l.length }); });
    const c = T('count', { n, all: asked.length }); if ($('qp-count').textContent !== c) $('qp-count').textContent = c;
    const b = $('qp-box'); b.value = A.text(); b.rows = Math.min(12, Math.max(3, n + 1));
    filter();
  }

  /* A follow-up is hidden while its option is not picked. Unanswered only: the question at hand stays, also once it is answered, until the reader goes on to another one: its note
     can still be written. What leaves above the reader does not move the page under them. */
  const only = $('qp-only'); let here = null, next = null;
  /* It is on until the reader turns it off, and what they chose is kept for this page, one document as on a design page. Nothing leaves the page until that is known. */
  const ALL = 'shown', view = bfStore({ key: 'bf-questions-' + D.key + '-view', name: 'view', known: id => id === ALL, clean: v => ({ ...(v && typeof v.all === 'boolean' && { all: v.all }), ...(v && typeof v.all_at === 'string' && { all_at: v.all_at }) }),
    kinds: { all: ['all', 'all_at'] }, paint: () => chosen(), status: () => chosen() });
  const hides = () => { const s = view.state(); return only.checked && (typeof (view.M[ALL] || {}).all === 'boolean' || s.synced || s.late || s.mode === 'local'); };
  function chosen() { const on = (view.M[ALL] || {}).all !== true; if (on !== only.checked) { only.checked = on; here = next = null; } filter(); }
  function filter(still) {
    const at = still && still.el.getBoundingClientRect().top;
    Q.forEach(q => { q.el.hidden = !A.shown(q) || hides() && q !== here && q !== next && answer(q).done; });
    G.forEach(g => { g.el.hidden = g.items.every(q => q.el.hidden); });
    $('qp-all').hidden = !(hides() && Q.every(q => !A.shown(q) || answer(q).done));
    if (still) { const by = still.el.getBoundingClientRect().top - at; if (by) scrollBy({ top: by, behavior: 'instant' }); }
  }
  const go = q => { if (q !== here) { here = q; if (hides()) filter(q); } };
  only.addEventListener('change', () => { here = next = null; view.change(ALL, { all: !only.checked, all_at: new Date().toISOString() }); filter(); });
  /* A press is finished before anything leaves the page, or it would land on what moved under it. */
  let down = false;
  const settle = () => { if (!down && next) { const q = next; next = null; go(q); } };
  const at = q => { next = q; setTimeout(settle, 0); };
  const release = () => setTimeout(() => { down = false; settle(); }, 0);
  addEventListener('pointerdown', () => { down = true; }, true); addEventListener('pointerup', release, true); addEventListener('pointercancel', release, true);
  $('qp-main').addEventListener('focusin', e => { const b = e.target.closest('.qp-q'); if (b) at(Q.find(q => q.el === b)); });

  $('qp-next').addEventListener('click', () => {
    const q = Q.find(x => A.shown(x) && !answer(x).done); if (!q) return say(T('allDone'));
    next = null; here = q; filter();
    (answer(q).need ? q.own || q.ta : q.radios[0]).focus({ preventScroll: true });
    q.el.scrollIntoView({ block: 'start', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
  });
  const bar = $('qp-bar'), size = () => document.documentElement.style.setProperty('--qp-bar', bar.offsetHeight + 'px');
  /* Copying is offered only where sending is not possible, or did not work. */
  function byHand(on) { $('qp-copy').hidden = $('qp-hand').hidden = !on; size(); }
  A.done($('qp-done')); A.copy($('qp-copy'), $('qp-box'));
  /* what stays is there until the reader goes on */
  let tt = 0, stays = false;
  function say(s, stay) { const t = $('toast'); t.textContent = s; t.hidden = !s; clearTimeout(tt); stays = !!stay; if (!stay) tt = setTimeout(() => { t.hidden = true; }, 8000); }
  const goesOn = e => { if (stays && !A.busy() && !$('toast').contains(e.target)) { stays = false; $('toast').hidden = true; } };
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
  only.checked = true; view.unsent(); A.start(); view.start();

  size(); addEventListener('resize', size);
  /* the questions of the page are ids of it too: "question 2" in a text says what question 2 asks */
  const ids = Object.assign({}, D.glossary && D.glossary.ids);
  Q.forEach(q => { const was = ids[q.id]; ids[q.id] = { kind: 'question', label: T('question'), title: plain(q.text), also: was ? [was].concat(was.also || []) : [] }; });
  bfTips($('app'), { contract: 'glossary/1', ids }, { old: T('tipOld'), top: () => bar.getBoundingClientRect().bottom });
  window.__ready = true;
}
