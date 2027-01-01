/* The links of an example (article.py puts this at its top). For them its page has the address of the article, so a browser would load the article into the frame,
   or show the frame as blocked. This leads a link to its place inside the example, and one that leads elsewhere does nothing. It is no base element, because the policy of an app can forbid one. */
{
  /* The first act of this page: one end of a channel goes to kit.js, and over the other it hears that the reader really pressed here. No script of the example has run yet, so
     none gets the channel, and what one changes later in the browser's own functions is not called here. After document.open() nothing listens, and then a tap is as one on a closed frame. */
  const call = Reflect.apply, post = MessagePort.prototype.postMessage, { port1: port, port2 } = new MessageChannel();
  parent.postMessage('bf-press', '*', [port2]);
  addEventListener('pointerdown', e => { if (e.isTrusted) call(post, port, [1]); }, true);
  const target = e => { const a = e.composedPath().find(x => x instanceof Element && /^(a|area)$/i.test(x.localName)); return a ? a.getAttribute('href') ?? a.getAttribute('xlink:href') : null; };
  /* scrolls what stands in this page alone: scrollIntoView would move the article too */
  const go = to => {
    if (!to.trim().startsWith('#')) return;
    let id = to.trim().slice(1); try { id = decodeURIComponent(id); } catch (x) {}
    const there = id && (document.getElementById(id) || document.getElementsByName(id)[0]);
    if (!there) { if (!id || id === 'top') scrollTo({ top: 0, behavior: 'instant' }); return; }
    for (let b = there.parentElement; b && b !== document.body && b !== document.documentElement; b = b.parentElement) {
      if (/auto|scroll/.test(getComputedStyle(b).overflowY)) b.scrollBy({ top: there.getBoundingClientRect().top - b.getBoundingClientRect().top - b.clientTop, behavior: 'instant' });
    }
    scrollBy({ top: there.getBoundingClientRect().top, behavior: 'instant' });
  };
  const leads = to => to !== null && !/^\s*javascript:/i.test(to);
  addEventListener('click', e => { const to = target(e); if (!leads(to) || e.defaultPrevented) return; e.preventDefault(); go(to); });
  /* a handler that stops the press before it comes up here: the link is held at once, and followed unless that handler cancels it too */
  addEventListener('click', e => {
    const to = target(e); if (!leads(to)) return;
    ['stopPropagation', 'stopImmediatePropagation'].forEach(k => {
      const stop = e[k].bind(e);
      e[k] = () => { stop(); if (e.defaultPrevented) return; let own = false; e.preventDefault(); e.preventDefault = () => { own = true; }; setTimeout(() => { if (!own) go(to); }); };
    });
  }, true);
  /* a middle click would open the address of the article in a new tab */
  addEventListener('auxclick', e => { if (target(e) !== null) e.preventDefault(); }, true);
  /* The focus comes only when the reader is in the example: they may be typing an answer in the article, or about to press Send there. So focus() does nothing while they
     are elsewhere, and a call that opens or presses something, such as showModal(), runs while nothing here can take the focus (inert). What still takes it from a text
     field, kit.js sends back. */
  [HTMLElement, SVGElement].forEach(P => { const focus = P.prototype.focus; P.prototype.focus = function (o) { if (document.hasFocus()) focus.call(this, o); }; });
  window.focus = () => {};
  const quiet = (P, ...names) => names.forEach(k => {
    const call = P.prototype[k]; if (!call) return;
    P.prototype[k] = function (...given) {
      if (document.hasFocus()) return call.apply(this, given);
      const held = [this, ...document.querySelectorAll('body, dialog, [popover]')].filter(e => e instanceof HTMLElement && !e.inert);
      held.forEach(e => { e.inert = true; });
      try { return call.apply(this, given); } finally { held.forEach(e => { e.inert = false; }); }
    };
  });
  quiet(HTMLDialogElement, 'show', 'showModal', 'close', 'requestClose'); quiet(HTMLElement, 'click', 'showPopover', 'hidePopover', 'togglePopover');
  [HTMLFormElement, HTMLInputElement, HTMLSelectElement, HTMLTextAreaElement, HTMLButtonElement].forEach(P => quiet(P, 'reportValidity', 'select'));
  quiet(EventTarget, 'dispatchEvent');
}
