/* Approve and Reject on an article, as on the page of the gate. It needs send.js. article.py wrote the sentences for this one page, and the engine takes
   them only while this page is the one that was linked last. A first press says what it does, and a second one sends. The notes of the reader go along with a no,
   each with its point. A yes takes nothing along, because the engine takes it only alone.
     const paint = bfGate({ slot, key, press, own, button, say, show, notes, sent });
   `slot` is the element they stand in and `key` names what this browser keeps of the last press. `press` holds the gate, the number of promises, the sentences
   and the words of the buttons. That of a design can have a third sentence, `approve_later`, a yes that lets the build wait. `own`, `button`, `say` and `show` are those of kit.js. `notes()` gives the notes that were not sent yet, as send.js
   takes them, and `sent(notes)` is called when they arrived. `paint()` says again what goes along, after a note changed. */
const bfGate = ({ slot, key: KEY, press: G, own, button, say, show, notes, sent: arrived }) => {
  const words = (k, v) => Object.keys(v || {}).reduce((x, n) => x.split('{' + n + '}').join(String(v[n])), G.words[k] || ''), many = (k, n, v) => words(n === 1 && G.words[k + 'One'] ? k + 'One' : k, Object.assign({ n }, v));
  const post = bfSend.to(() => document.querySelector('h1') || document.body);
  const sent = () => { try { return localStorage.getItem(KEY); } catch (e) { return ''; } }, WAS = { approve: 'pressWasApproved', approve_later: 'pressWasApprovedLater', reject: 'pressWasRejected' }, SEND = { approve: 'pressSendYes', approve_later: 'pressSendLater', reject: 'pressSendNo' }, GONE = { approve: 'pressSentYes', approve_later: 'pressSentLater', reject: 'pressSentNo' };
  const last = () => { const w = Object.keys(WAS).find(k => G[k] && G[k] === sent()); return w ? words(WAS[w]) : ''; };
  let what = '', busy = false, at = 0;
  const covers = own('p'), note = own('textarea', 'bf-area'), lab = own('label', '', words('pressNoteLabel'), note), told = own('p', 'bf-said'), hand = own('textarea', 'bf-area'), copy = own('label', '', words('pressCopy'), hand);
  const state = (text, by) => { say(told, text); show(copy, !!by); hand.value = by || ''; };
  const paint = () => {
    const n = notes().length, yes = what !== 'reject'; if (!what) return;
    say(covers, [yes ? many('pressCovers', G.promises, { gate: G.gate }) : words('pressRejects', { gate: G.gate }), what === 'approve_later' ? words('pressLets') : yes && G.approve_later ? G.starts : '', n ? many(yes ? 'pressNotesStay' : 'pressNotes', n) : '', yes ? words('pressRule') : ''].filter(Boolean).join(' '));
  };
  const turn = w => {
    what = w; show(first, !w); show(ask, !!w); if (!w) return;
    paint();
    show(lab, w === 'reject'); say(send, words(SEND[w])); state(''); (w === 'reject' ? note : covers).focus();
  };
  const pick = w => () => { if (busy) return; at = Date.now(); turn(w); };
  async function go() {
    /* the second click of a double click is no second press */
    if (busy || !what || Date.now() - at < 500) return;
    const w = what, along = w === 'reject' ? notes() : [], no = { sentence: G[w], mark: G.note, typed: w === 'reject' ? bfSend.clean(note.value).trim() : '', notes: along }, says = bfSend.noes(no, words);
    busy = true; send.setAttribute('aria-disabled', 'true'); state(words('pressSending'));
    const got = await post.send(says);
    if (got.sent) { try { localStorage.setItem(KEY, G[w]); } catch (e) {} }
    if (got.sent === says.length) { turn(''); if (along.length) arrived(along); state([words(GONE[w]), along.length ? many('pressNotesSent', along.length) : ''].filter(Boolean).join(' ')); yes.focus({ preventScroll: true }); }
    /* the text to copy holds all of it, in one piece */
    else state([got.sent ? words('pressSentSome', { i: got.sent, n: says.length }) : words(got.sure ? 'pressFailed' : 'pressUnsure'), words('press_' + got.code)].filter(Boolean).join(' '), bfSend.noes(no, words, Infinity)[0]);
    busy = false; send.removeAttribute('aria-disabled');
  }
  const yes = button(words('pressApprove'), pick('approve')), no = button(words('pressReject'), pick('reject')), send = button('', go, 'bf-done'), back = button(words('pressBack'), () => { if (busy) return; turn(''); state(last()); yes.focus(); });
  const starts = own('p', '', G.starts), later = G.approve_later ? button(words('pressApproveLater'), pick('approve_later')) : null;
  /* with a second yes each stands with what it starts, and the no on a line of its own */
  const ways = later && own('div', 'bf-gate-ways', own('div', '', yes, starts), own('div', '', later, own('p', '', G.starts_later)));
  const first = later ? own('div', '', ways, own('div', 'bf-gate-acts', no)) : own('div', 'bf-gate-acts', yes, no), ask = own('div', '', covers, lab, own('div', 'bf-gate-acts', send, back)), box = own('div', 'bf-gate', ...(later ? [] : [starts]), first, ask, told, copy);
  box.setAttribute('role', 'group'); box.setAttribute('aria-label', words('pressLabel')); told.setAttribute('role', 'status'); covers.tabIndex = -1; note.rows = hand.rows = 3; hand.readOnly = true;
  /* a held key is one press */
  box.addEventListener('keydown', e => { if (e.repeat && e.target.closest('button')) e.preventDefault(); });
  slot.append(box); turn(''); state(last());
  return paint;
};
