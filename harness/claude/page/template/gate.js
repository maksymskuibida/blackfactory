/* Approve and Reject on an article, as on the page of the gate. It needs send.js. article.py wrote both sentences for this one page, and the engine takes
   them only while this page is the one that was linked last. A first press says what it does, and a second one sends. Picked answers go before a yes, with
   Done, so that a "no" in one is about its own line.
     bfGate({ slot, key, press, own, button, say, show, open, unsent });
   `slot` is the element they stand in and `key` names what this browser keeps of the last press. `press` holds the gate, the number of promises, both sentences
   and the words of the buttons. `own`, `button`, `say` and `show` are those of kit.js. `open()` is how many questions are open, and `unsent()` says in words that
   picked answers were not sent, or nothing. */
const bfGate = ({ slot, key: KEY, press: G, own, button, say, show, open, unsent }) => {
  const words = (k, v) => Object.keys(v || {}).reduce((x, n) => x.split('{' + n + '}').join(String(v[n])), G.words[k] || ''), many = (k, n, v) => words(n === 1 && G.words[k + 'One'] ? k + 'One' : k, Object.assign({ n }, v));
  const post = bfSend.to(() => document.querySelector('h1') || document.body);
  const sent = () => { try { return localStorage.getItem(KEY); } catch (e) { return ''; } }, last = () => sent() === G.approve ? words('pressWasApproved') : sent() === G.reject ? words('pressWasRejected') : '';
  let what = '', busy = false, at = 0;
  const covers = own('p'), note = own('textarea', 'bf-area'), lab = own('label', '', words('pressNoteLabel'), note), told = own('p', 'bf-said'), hand = own('textarea', 'bf-area'), copy = own('label', '', words('pressCopy'), hand);
  const state = (text, by) => { say(told, text); show(copy, !!by); hand.value = by || ''; };
  const turn = w => {
    what = w; show(first, !w); show(ask, !!w); if (!w) return;
    const n = open();
    say(covers, w === 'approve' ? many('pressCovers', G.promises, { gate: G.gate }) + ' ' + (n ? many('pressOpen', n) + ' ' : '') + words('pressRule') : words('pressRejects', { gate: G.gate }));
    show(lab, w === 'reject'); say(send, words(w === 'approve' ? 'pressSendYes' : 'pressSendNo')); state(''); (w === 'reject' ? note : covers).focus();
  };
  const pick = w => () => { if (busy) return; if (w === 'approve' && unsent()) return state(unsent()); at = Date.now(); turn(w); };
  async function go() {
    /* the second click of a double click is no second press */
    if (busy || !what || Date.now() - at < 500) return;
    if (what === 'approve' && unsent()) { turn(''); return state(unsent()); }
    const w = what, text = w === 'reject' ? bfSend.clean(note.value).trim() : '', says = G[w] + (text ? bfSend.cut('\n' + G.note + ' ' + text, bfSend.HOLDS - bfSend.size8(G[w])) : '');
    busy = true; send.setAttribute('aria-disabled', 'true'); state(words('pressSending'));
    const got = await post.send([says]);
    if (got.sent) { try { localStorage.setItem(KEY, G[w]); } catch (e) {} turn(''); state(words(w === 'approve' ? 'pressSentYes' : 'pressSentNo')); yes.focus({ preventScroll: true }); }
    else state([words(got.sure ? 'pressFailed' : 'pressUnsure'), words('press_' + got.code)].filter(Boolean).join(' '), says);
    busy = false; send.removeAttribute('aria-disabled');
  }
  const yes = button(words('pressApprove'), pick('approve')), no = button(words('pressReject'), pick('reject')), send = button('', go, 'bf-done'), back = button(words('pressBack'), () => { if (busy) return; turn(''); state(last()); yes.focus(); });
  const first = own('div', 'bf-gate-acts', yes, no), ask = own('div', '', covers, lab, own('div', 'bf-gate-acts', send, back)), box = own('div', 'bf-gate', first, ask, told, copy);
  box.setAttribute('role', 'group'); box.setAttribute('aria-label', words('pressLabel')); told.setAttribute('role', 'status'); covers.tabIndex = -1; note.rows = hand.rows = 3; hand.readOnly = true;
  /* a held key is one press */
  box.addEventListener('keydown', e => { if (e.repeat && e.target.closest('button')) e.preventDefault(); });
  slot.append(box); turn(''); state(last());
};
