/* The times that the engine wrote, as the clock of the reader shows them. Shared by the page of a gate and the articles. It needs no other file.
     bfTimes(root);
   The engine writes a time in UTC, such as 2026-01-02T09:30:00Z, because it does not know where the reader is. Each such time below `root` is shown in the
   reader's own time zone, with its name, and the exact one stands in its title. Call it only for what the engine wrote: in the words of a promise a time
   stays as it was approved. What stands in <code> stays too. */
{
  const TIME = /(?<![\w-])\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ(?!\w)/g;
  window.bfTimes = root => {
    if (!root) return;
    const nodes = [], w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (w.nextNode()) { const p = w.currentNode.parentElement; if (p && !p.closest('code, time, script, style, textarea') && w.currentNode.nodeValue.search(TIME) >= 0) nodes.push(w.currentNode); }
    const form = new Intl.DateTimeFormat(document.documentElement.lang || 'en-GB', { day: 'numeric', month: 'long', year: 'numeric', hour: '2-digit', minute: '2-digit', timeZoneName: 'short' });
    nodes.forEach(n => {
      const text = n.nodeValue, out = document.createDocumentFragment(); let last = 0;
      for (const m of text.matchAll(TIME)) {
        const at = new Date(m[0]); if (isNaN(at)) continue;
        const t = document.createElement('time'); t.dateTime = t.title = m[0]; t.textContent = form.format(at);
        out.append(text.slice(last, m.index), t); last = m.index + m[0].length;
      }
      out.append(text.slice(last)); n.replaceWith(out);
    });
  };
}
