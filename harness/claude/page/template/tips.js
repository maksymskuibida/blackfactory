/* Tooltips of ids, shared by every page of the tool. It needs tips.css and no other file.
     bfTips(root, glossary, { old: 'the words around the tip of an earlier run, with {tip} in it', top: () => pixels a sticky bar covers });
   Call it again for any part that is written into the page later: what is wrapped already stays as it is. The third argument is optional.
   `glossary` is {"contract": "glossary/1", "ids": {ID: {kind, label, title, run, also}}}. A tip reads "Label ID: title", one line
   for each thing of that id, always written as text and never as HTML.
   An id is found by its exact letters as a whole word, the longest first. An id that is an ordinary word or a number of up to
   four digits is found only after its label ("question 2", "gate design") or alone inside <code>. What is a part of a path,
   a file name, an address or a longer word (wip/D-1, D-1.md, D-1-old) is no id. ids.py and the panel follow the same rules.
   A tip is shown on hover, on keyboard focus and on a tap. A second tap, Escape or a press elsewhere closes it. An id inside a link, a button or an
   option gives its tip to that control: a link shows the tip on the first tap and is followed on the second. */
{
  const CONTROL = 'a[href], button, label, summary, [role="button"]', SKIP = 'script, style, textarea, input, select, svg, title, .bf-id, #bf-tip, [data-bf-skip]';
  /* an id that the engine makes is no word, also with no digit in it: from a hash (S-abcdef), from another id (chg-total) or for a row (check.unit) */
  const ORDINARY = /^(?!(?:[A-Z]{1,3}-[0-9a-f]{6,}|(?:chg|fix)-.+|[a-z]+\..+|since-promises|lines-skipped)$)(?:[0-9]{1,4}|[^0-9]+)$/;
  const safe = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const IDS = Object.create(null), FIND = new WeakMap(), W = {}, has = id => id in IDS;
  const things = id => [IDS[id]].concat(IDS[id].also || []), label = e => e.label || e.kind;
  const line = (id, e) => { const s = label(e) + ' ' + id + ': ' + e.title; return e.run === 'old' && W.old ? W.old.split('{tip}').join(s) : s; };

  /* a hit that is a part of a path is no id; in a list of ids, such as D-1/D-2, each one is */
  const SLASH = /[\/\\]/, LISTED = /(?:^|[^A-Za-z0-9_\/\\.-])(?:[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*\/)+$/, LIST = /^(?:\/[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*)+(?![A-Za-z0-9_\/\\-])/;
  const inPath = (text, at, end) => (SLASH.test(text.charAt(at - 1)) && !LISTED.test(text.slice(0, at))) || (SLASH.test(text.charAt(end)) && !LIST.test(text.slice(end)));

  /* the pattern that finds the ids of a glossary, made once for each glossary */
  function finder(glossary) {
    if (FIND.has(glossary)) return FIND.get(glossary);
    const own = glossary.contract === 'glossary/1' && glossary.ids || {};
    Object.assign(IDS, own);
    const byLength = Object.keys(own).sort((a, b) => b.length - a.length);
    const parts = byLength.map(id => {
      if (!ORDINARY.test(id)) return safe(id);
      const any = c => { const l = c.toLowerCase(), u = c.toUpperCase(); return l === u ? safe(c) : '[' + safe(l) + safe(u) + ']'; };
      return '(?<=(?:^|[^A-Za-z0-9])(?:' + things(id).map(e => [...label(e)].map(any).join('')).join('|') + ')\\s)' + safe(id);
    });
    const find = parts.length ? new RegExp('(?<![A-Za-z0-9_-])(?:' + parts.join('|') + ')(?![A-Za-z0-9_]|[.-][A-Za-z0-9])|[A-Za-z][A-Za-z0-9+.-]*:\\/\\/\\S+', 'g') : null;
    FIND.set(glossary, find); return find;
  }

  window.bfTips = (root, glossary, words) => {
    Object.assign(W, words); const find = root && glossary && finder(glossary); if (!find) return;
    const nodes = [], w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (w.nextNode()) { const p = w.currentNode.parentElement; if (p && !p.closest(SKIP)) nodes.push(w.currentNode); }
    nodes.forEach(n => {
      const text = n.nodeValue, whole = text.trim(), out = document.createDocumentFragment(), hits = [];
      if (n.parentElement.matches('code') && n.parentElement.textContent.trim() === whole && has(whole)) hits.push([text.indexOf(whole), whole]);
      else { find.lastIndex = 0; for (let m; (m = find.exec(text));) if (has(m[0]) && !inPath(text, m.index, m.index + m[0].length)) hits.push([m.index, m[0]]); }
      if (!hits.length) return;
      const control = n.parentElement.closest(CONTROL); let last = 0;
      hits.forEach(([at, id]) => {
        const s = document.createElement('span'); s.className = 'bf-id'; s.textContent = id;
        if (control) { const l = (control.dataset.bfIds || '').split(' ').filter(Boolean); if (!l.includes(id)) control.dataset.bfIds = l.concat(id).join(' '); }
        else { s.tabIndex = 0; s.dataset.bfIds = id; }
        out.append(text.slice(last, at), s); last = at + id.length;
      });
      out.append(text.slice(last)); n.replaceWith(out);
    });
  };

  /* ---- the one tip of the page */
  let tip = null, host = null, timer = 0;
  const hostOf = t => { const h = t && t.closest ? t.closest('[data-bf-ids]') : null; return h && h.dataset.bfIds.split(' ').some(has) ? h : null; };
  function hide() { clearTimeout(timer); if (!host) return; host.removeAttribute('aria-describedby'); host = null; tip.hidden = true; }
  function show(el) {
    clearTimeout(timer); if (el === host) return; hide();
    if (!tip) { tip = document.createElement('div'); tip.id = 'bf-tip'; tip.setAttribute('role', 'tooltip'); }
    tip.textContent = '';
    el.dataset.bfIds.split(' ').filter(has).forEach(id => things(id).forEach(e => { const p = document.createElement('p'); p.textContent = line(id, e); tip.append(p); }));
    host = el; el.setAttribute('aria-describedby', 'bf-tip');
    /* over a control the tip lets a press through to what lies under it */
    tip.classList.toggle('through', el.matches(CONTROL));
    document.body.append(tip); tip.hidden = false; tip.style.left = tip.style.top = '0px';
    const zero = tip.getBoundingClientRect(), at = (el.querySelector('.bf-id') || el).getClientRects()[0] || el.getBoundingClientRect(), wide = document.documentElement.clientWidth;
    const left = Math.max(8, Math.min(at.left, wide - zero.width - 8)), above = at.top - zero.height - 6, top = above >= (W.top ? W.top() : 0) + 4 ? above : at.bottom + 6;
    tip.style.left = left - zero.left + 'px'; tip.style.top = top - zero.top + 'px';
  }
  const later = () => { clearTimeout(timer); timer = setTimeout(() => { if (!host || !host.matches(':focus-visible, :focus-within')) hide(); }, 150); };

  let touch = false, wasOpen = null;
  addEventListener('pointerdown', e => { touch = e.pointerType !== 'mouse'; wasOpen = host; if (host && hostOf(e.target) !== host && !tip.contains(e.target)) hide(); }, true);
  document.addEventListener('pointerover', e => { if (e.pointerType !== 'mouse') return; const h = hostOf(e.target); if (h) show(h); else if (tip && tip.contains(e.target)) clearTimeout(timer); else if (host) later(); });
  document.addEventListener('focusin', e => { const h = hostOf(e.target); if (h) show(h); else if (host) hide(); });
  document.addEventListener('focusout', () => { if (host) later(); });
  /* on the window and before every other listener, so that the first tap on a link does not also reach the page's own jump */
  addEventListener('click', e => {
    const h = hostOf(e.target); if (!h) return;
    const tapped = touch && e.detail > 0; touch = false;
    if (tapped && h.matches('a[href]') && wasOpen !== h) { e.preventDefault(); e.stopImmediatePropagation(); }
    if (tapped && wasOpen === h) hide(); else if (tapped || !h.matches(CONTROL)) show(h);
  }, true);
  addEventListener('keydown', e => { if (e.key === 'Escape' && host) hide(); }, true);
  addEventListener('resize', hide);
}
