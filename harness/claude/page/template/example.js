/* The links of an example (article.py puts this at its top). For them its page has the address of the article, so a browser would load the article into the frame,
   or show the frame as blocked. This leads a link to its place inside the example, and one that leads elsewhere does nothing. It is no base element, because the policy of an app can forbid one. */
{
  /* The first act of this page: the ends of two channels go to kit.js, and over one it hears that the reader really pressed here, with the mouse or a tap. No script of the example has run yet, so
     none gets the channel, and what one changes later in the browser's own functions is not called here. After document.open() nothing listens, and then a tap is as one on a closed frame. */
  const call = Reflect.apply, post = MessagePort.prototype.postMessage, { port1: port, port2: told } = new MessageChannel(), { port1: hears, port2: asks } = new MessageChannel();
  parent.postMessage('bf-press', '*', [told, asks]);
  /* A finger that scrolls begins with the same event as a tap, so it counts when it is lifted near where it came down. */
  const own = (P, k) => { const get = Object.getOwnPropertyDescriptor(P.prototype, k).get; return e => call(get, e, []); };
  const kind = own(PointerEvent, 'pointerType'), x = own(MouseEvent, 'screenX'), y = own(MouseEvent, 'screenY'), far = Math.hypot; let from = null;
  addEventListener('pointerdown', e => { if (!e.isTrusted) return; if (kind(e) === 'mouse') call(post, port, [1]); else from = [x(e), y(e)]; }, true);
  addEventListener('pointerup', e => { if (e.isTrusted && from && far(x(e) - from[0], y(e) - from[1]) < 16) call(post, port, [1]); from = null; }, true);
  addEventListener('pointercancel', () => { from = null; }, true);
  /* back to where the reader was in here, when another example took the focus */
  const focus = HTMLElement.prototype.focus, drawn = SVGElement.prototype.focus, here = Document.prototype.hasFocus, front = window.focus; let last = null;
  addEventListener('focusin', e => { last = e.composedPath()[0]; }, true); addEventListener('pointerdown', () => { last = null; }, true);
  const data = own(MessageEvent, 'data'), now = performance.now.bind(performance); let asked = -1e3;
  const again = () => { if (last && last.isConnected) call(last instanceof SVGElement ? drawn : focus, last, [{ preventScroll: true }]); else call(front, window, []); };
  /* The kit asks over a channel of its own. While this runs, window.event is its message, and a script of the example that the focus sets off gets the port from there. So nothing
     that is sent over that port is listened to, and the one that says a press takes no message. */
  hears.onmessage = m => { if (data(m) === 1) { asked = now(); again(); } else if (!call(here, document, [])) call(post, port, [4]); };
  /* when the page had to help, the focus comes after its word, and the browser has forgotten the place */
  addEventListener('focus', e => { if (e.isTrusted && e.target === window && last && now() - asked < 200) again(); }, true);
  /* Tab that leads to nothing more in here, and so out of this page */
  const key = own(KeyboardEvent, 'key'); let tab = false;
  addEventListener('keydown', e => { tab = e.isTrusted && key(e) === 'Tab'; }, true);
  ['keyup', 'focusin', 'pointerdown'].forEach(k => addEventListener(k, () => { tab = false; }, true));
  addEventListener('blur', e => { if (e.isTrusted && e.target === window) call(post, port, [tab ? 2 : 3]); }, true);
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
  [HTMLElement, SVGElement].forEach(P => { const call = P.prototype.focus; P.prototype.focus = function (o) { if (document.hasFocus()) call.call(this, o); }; });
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
