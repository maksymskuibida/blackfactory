/* Keeping what a reader leaves on a page, shared by the design page and the kit of an article. One store is one collection of the page's
   database, with one document for each id, and a copy in this browser:
     const store = bfStore({ key, name, known, clean, kinds, paint, status });
   `key` names the copy in the browser, `name` the collection, `known(id)` says whether this page has that id, `clean(data)` takes only the
   known fields of a document, `kinds` holds the fields that belong together, each with a time `<kind>_at`, `paint()` draws the page and `status()` its save status.
   It gives M (what is kept, by id), rest (documents of ids that this page does not have), dirty (what is not in the database yet), change(id, fields),
   state(), unsent() to read what an earlier visit could not send, and start(). Without the database everything stays in this browser. */
function bfStore({ key, name, known, clean, kinds, paint, status }) {
  /* an id may be any word, also one that every object of the language has, such as constructor */
  const [M, rest, dirty, inflight, exists, writing, old, wroteAt, waiting] = Array.from({ length: 9 }, () => Object.create(null));
  let DB = null, mode = 'loading', busy = 0, failed = false, synced = false, late = false;
  const mk = id => M[id] || (M[id] = {});

  /* A mark that waited in this browser gives way to a newer one of the same kind that the store already holds. */
  function fresher(patch, stored) {
    Object.keys(kinds).forEach(k => { const at = k + '_at'; if (patch[at] && stored[at] && stored[at] > patch[at]) kinds[k].forEach(f => { delete patch[f]; }); });
    return Object.keys(patch).length ? patch : null;
  }

  function loadLocal() { try { const v = JSON.parse(localStorage.getItem(key) || '{}'); Object.keys(v).forEach(id => { if (known(id)) M[id] = Object.assign(clean(v[id]), dirty[id] || {}); else rest[id] = v[id]; }); } catch (e) {} }
  function saveLocal() { try { localStorage.setItem(key, JSON.stringify(Object.assign({}, rest, M))); } catch (e) {} }
  /* What is not in the store yet is kept in this browser too, so a closed tab or a store that does not answer loses nothing. */
  const UNSENT = key + '-unsent';
  function keepUnsent() {
    try {
      const u = {};
      Object.keys(inflight).forEach(id => { u[id] = Object.assign({}, inflight[id]); });
      Object.keys(dirty).forEach(id => { u[id] = Object.assign(u[id] || {}, dirty[id]); });
      if (Object.keys(u).length) localStorage.setItem(UNSENT, JSON.stringify(u)); else localStorage.removeItem(UNSENT);
    } catch (e) {}
  }
  function loadUnsent() {
    try {
      const u = JSON.parse(localStorage.getItem(UNSENT) || '{}');
      Object.keys(u).forEach(id => { if (!known(id)) return; const c = clean(u[id]); if (Object.keys(c).length) { dirty[id] = c; old[id] = true; M[id] = Object.assign({}, c); } });
    } catch (e) {}
  }

  /* One write at a time for a document, four at a time for the page. A document that is there gets only the changed
     fields, so a mark made on another device is not written over. Whether it is there is known from the store's first
     full answer. Without that answer a write waits ten seconds at most, and then goes out as a change first, which the
     store refuses for a document that is not there, and only then as a new document. */
  let active = 0; const line = [];
  const slot = fn => new Promise(res => { const go = () => { active++; fn().then(v => { active--; res(v); const n = line.shift(); if (n) n(); }); }; if (active < 4) go(); else line.push(go); });
  const pause = ms => new Promise(r => setTimeout(r, ms));
  function send(id, patch) {
    const ref = DB.collection(name).doc(id), whole = () => ref.set(Object.assign({}, M[id]));
    const merge = () => ref.update(patch).catch(e => { if (e && e.code === 'invalid_argument') return whole(); throw e; });
    const once = () => (synced && !exists[id] ? whole() : merge());
    const again = e => { const c = e && e.code; if (c === 'invalid_argument' || c === 'quota_exceeded' || c === 'revoked') throw e; return pause(500 + Math.random() * 1500).then(once); };
    if (synced || !old[id]) return once().catch(again);
    /* a mark kept from an earlier visit is first held against what the store has now */
    return ref.get().then(s => {
      delete old[id];
      if (s && s.exists) { const v = clean(s.data()); fresher(patch, v); M[id] = Object.assign(v, patch, dirty[id] || {}); paint(); }
      return Object.keys(patch).length ? once().catch(again) : null;
    });
  }
  const ready = () => synced || late;
  const settle = (id, v) => { (waiting[id] || []).splice(0).forEach(r => r(v)); };
  function flush(id) {
    if (!DB || !ready()) return new Promise(res => { (waiting[id] = waiting[id] || []).push(res); });
    if (writing[id]) return writing[id];
    busy++; status();
    const run = () => {
      const patch = dirty[id]; delete dirty[id];
      if (!patch) return Promise.resolve(true);
      inflight[id] = patch;
      return slot(() => send(id, patch).then(() => { exists[id] = true; wroteAt[id] = Date.now(); delete inflight[id]; return true; }, () => { dirty[id] = Object.assign({}, patch, dirty[id] || {}); delete inflight[id]; return false; }))
        .then(ok => (ok && dirty[id] ? run() : ok));
    };
    writing[id] = run().then(ok => {
      delete writing[id]; busy--;
      if (!ok) failed = true; else if (!Object.keys(dirty).length) failed = false;
      keepUnsent(); status(); settle(id, ok);
      if (ok) Object.keys(dirty).forEach(k => { if (!writing[k]) flush(k); });
      return ok;
    });
    return writing[id];
  }
  /* Resolves to true (in the store), false (the store refused) or 'kept' (in this browser only: the page has no store). */
  function change(id, fields) {
    Object.assign(mk(id), fields);
    dirty[id] = Object.assign(dirty[id] || {}, fields);
    keepUnsent();
    if (mode === 'local') { saveLocal(); return Promise.resolve('kept'); }
    return flush(id);
  }
  function applySnap(snap) {
    const seen = {}, cached = !!(snap.metadata && snap.metadata.fromCache);
    snap.docs.forEach(d => {
      const id = d.id; seen[id] = true;
      if (!known(id)) { rest[id] = d.data(); return; }       /* what belongs to an id this version does not have stays in the store */
      const v = clean(d.data()); exists[id] = true;
      if (dirty[id] && old[id] && !cached) { const f = fresher(dirty[id], v); if (f) dirty[id] = f; else delete dirty[id]; }
      M[id] = Object.assign(v, inflight[id] || {}, dirty[id] || {});
    });
    if (!cached) {
      /* a document this page wrote a moment ago is not taken as gone because one answer does not show it yet */
      Object.keys(Object.assign({}, exists, M)).forEach(id => { if (seen[id] || Date.now() - (wroteAt[id] || 0) < 15000) return; exists[id] = false; if (!dirty[id] && !inflight[id]) delete M[id]; });
      Object.keys(old).forEach(k => { delete old[k]; });
      if (!synced) { synced = true; late = false; keepUnsent(); Object.keys(dirty).forEach(id => flush(id)); }
    }
    paint();
  }

  function local() {
    if (mode !== 'loading') return;
    mode = 'local'; loadLocal(); Object.keys(waiting).forEach(id => settle(id, 'kept')); saveLocal(); paint();
  }
  function live(db) {
    DB = db; mode = 'live';
    /* what this browser kept from a visit without the store gives way to the store, except what was never sent */
    Object.keys(M).forEach(id => { if (dirty[id]) M[id] = Object.assign({}, dirty[id]); else delete M[id]; });
    paint();
    /* after ten seconds without a full answer the status says so, and the marks of this visit are written all the same */
    const give = () => { if (!synced) { late = true; status(); Object.keys(dirty).forEach(id => flush(id)); } };
    const timer = setTimeout(give, 10000);
    let tries = 0;
    const listen = () => {
      try {
        db.collection(name).onSnapshot(s => { applySnap(s); if (synced) clearTimeout(timer); }, e => {
          /* a listener that could not be set up is tried again three times; any other end is final for this visit */
          if ((!e || e.code === 'unavailable') && tries < 3) { tries++; setTimeout(listen, 3000 * tries); return; }
          clearTimeout(timer); give();
        });
      } catch (e) { clearTimeout(timer); give(); }
    };
    listen();
  }
  function start() {
    window.addEventListener('online', () => { if (DB && ready()) Object.keys(dirty).forEach(id => flush(id)); });
    if (!window.claude || !window.claude.use) local();
    else {
      /* After ten seconds the page keeps your marks in this browser, and moves them to the store when it answers later. */
      const timer = setTimeout(local, 10000);
      Promise.resolve(window.claude.use('db')).then(db => { clearTimeout(timer); if (db) live(db); else local(); }, () => { clearTimeout(timer); local(); });
    }
  }
  return { M, rest, dirty, change, start, unsent: loadUnsent, state: () => ({ mode, busy, failed, synced, late }) };
}
