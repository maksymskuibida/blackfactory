/* Blocks: the concrete thing a text is about, shared by every page of the tool. It needs blocks.css and the colours of system.css.
     bfBlocks(list, words) gives the elements of a list of blocks, in its order, for the page to put where it wants.
   A block is one of these, as blocks_of in build.py checks it:
     {"type": "code", "name": "src/main.rs", "text": "the lines, with their indentation"}
     {"type": "tree", "name": "...", "text": "one name on each line, two spaces deeper for each level"}, what follows " # " is a side note
     {"type": "table", "name": "...", "head": ["..."], "rows": [["..."]]}
     {"type": "compare", "before": {"name": "...", "text": "..."}, "after": {"name": "...", "text": "..."}}
     {"type": "picture", "name": "what it shows", "src": "data:image/..."}
   `words` holds tree, table, compare, before, after, lines and rows; the last two have {n} in them. A block of more than FOLD lines or
   rows stands behind a fold. Every text goes in as text: nothing in a block is run or read as markup. */
{
  const FOLD = 12, IMAGE = /^data:image\/(?:png|jpeg|gif|webp|svg\+xml);base64,[A-Za-z0-9+/=]+$/;
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids.filter(k => k)); return e; };
  const lines = s => s.split('\n').length;
  /* what is wider or higher than its box can be reached with the keyboard, and only that */
  const reach = b => { if (b.scrollWidth > b.clientWidth + 1 || b.scrollHeight > b.clientHeight + 1) b.tabIndex = 0; else b.removeAttribute('tabindex'); };
  const watch = new ResizeObserver(l => l.forEach(x => reach(x.target)));
  function box(tag, name, ...kids) {
    const b = el(tag, 'bf-box', ...kids); b.setAttribute('role', 'group'); b.setAttribute('aria-label', name); watch.observe(b); return b;
  }
  const verbatim = (text, name) => box('pre', name, text);

  function tree(text, name) {
    const top = el('ul'), open = [top];
    text.split('\n').forEach(l => {
      const deep = Math.min((l.length - l.trimStart().length) / 2, open.length - 1), said = l.trimStart(), at = said.indexOf(' # ');
      open.length = deep + 1;
      const li = el('li', '', at < 0 ? said : said.slice(0, at), at >= 0 && el('span', 'bf-side', said.slice(at))), sub = el('ul');
      open[deep].append(li); li.append(sub); open.push(sub);
    });
    top.querySelectorAll('ul:empty').forEach(u => u.remove());
    return box('div', name, top);
  }
  function table(b, name) {
    const th = s => { const e = el('th', '', s); e.scope = 'col'; return e; };
    return box('div', name, el('table', '', el('thead', '', el('tr', '', ...b.head.map(th))), el('tbody', '', ...b.rows.map(r => el('tr', '', ...r.map(c => el('td', '', c)))))));
  }
  function picture(b) {
    const i = el('img'), p = box('div', b.name, i); i.alt = b.name; i.addEventListener('load', () => reach(p));
    if (IMAGE.test(b.src)) i.src = b.src;
    return p;
  }

  window.bfBlocks = (list, words) => (list || []).map(b => {
    const name = b.name || words[b.type] || '', side = k => { const n = b[k].name || words[k]; return el('div', '', el('span', 'bf-name', n), verbatim(b[k].text, n)); };
    const long = b.type === 'table' ? b.rows.length : b.type === 'compare' ? Math.max(lines(b.before.text), lines(b.after.text)) : b.type === 'picture' ? 0 : lines(b.text);
    const body = b.type === 'code' ? verbatim(b.text, name) : b.type === 'tree' ? tree(b.text, name) : b.type === 'table' ? table(b, name) : b.type === 'picture' ? picture(b) : el('div', 'bf-pair', side('before'), side('after'));
    const cls = 'bf-block bf-' + b.type;
    if (long > FOLD) return el('details', cls + ' bf-fold', el('summary', '', el('span', 'bf-name', name), el('span', 'bf-long', words[b.type === 'table' ? 'rows' : 'lines'].replace('{n}', long))), body);
    return el('figure', cls, b.name && el('figcaption', 'bf-name', b.name), body);
  });
}
