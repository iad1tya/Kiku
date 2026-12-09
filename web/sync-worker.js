import init, { QuietSync, seed, seed_backed, seed_dir, evict } from "./quiet_sync.js";
import { fetchAll } from "./ahead.js";

const AHEAD = 6, AHEAD_BYTES = 8 << 20, STALL = 30_000;
const STEP = 3000, QUIET = 1500, MOST = 30_000, POLL = 60_000, FULL = 3_600_000, PING = 45_000, MAX_BACKOFF = 300_000;

const ROOT = "quiet";

const TAB = [...crypto.getRandomValues(new Uint8Array(4))].map((b) => b.toString(16).padStart(2, "0")).join("");

let w = null;
let opfs = null;
let ready = false;
let account = null;
let signedOut = false;
let stale = false;
const libs = new Map();
const queue = [];
const fetching = new Set();
let stepping = false;
let chain = Promise.resolve();

const kept = new Map();
const BIG = 32 * 1024;

const keepable = (path, len) => len >= BIG && (path.startsWith("/Cloud/") || path.startsWith("/Local/"));

self.quietRead = (path) => {
  const f = kept.get(path);
  if (!f) return null;
  try { return new Uint8Array(new FileReaderSync().readAsArrayBuffer(f)); }
  catch (e) { console.warn("opfs read", path, e); return null; }
};

const later = (f) => (chain = chain.then(f).catch((e) => { console.error(e); }));

onmessage = (e) => later(() => handle(e.data));

function post(m, transfer = []) { postMessage(m, transfer); }

function deviceName() {
  const ua = navigator.userAgent;
  const browser = /Edg\
  const os = /iPhone|iPad/.test(ua) ? "iOS" : /Android/.test(ua) ? "Android" : /Mac OS X/.test(ua) ? "macOS" : /Windows/.test(ua) ? "Windows" : /Linux/.test(ua) ? "Linux" : "";
  return os ? `${browser} on ${os}` : browser;
}

async function folderOf(path, create) {
  let d = opfs;
  const parts = path.split("/").filter(Boolean);
  const name = parts.pop();
  for (const p of parts) d = await d.getDirectoryHandle(p, { create });
  return [d, name];
}

async function loadAll(dir = opfs, prefix = "") {
  let n = 0;
  for await (const [name, h] of dir.entries()) {
    const path = `${prefix}/${name}`;
    if (h.kind === "directory") { seed_dir(path); n += await loadAll(h, path); continue; }
    const f = await h.getFile();
    if (keepable(path, f.size)) { kept.set(path, f); seed_backed(path, f.size, f.lastModified); }
    else seed(path, new Uint8Array(await f.arrayBuffer()), f.lastModified);
    n++;
  }
  return n;
}

async function writeFile(path, bytes) {
  const [d, name] = await folderOf(path, true);
  const f = await d.getFileHandle(name, { create: true });

  const h = await f.createSyncAccessHandle();
  try { h.truncate(0); h.write(bytes, { at: 0 }); h.flush(); } finally { h.close(); }
  return f.getFile();
}

function written(path, file, len) {
  if (keepable(path, len)) { kept.set(path, file); if (!evict(path, len)) kept.delete(path); }
  else kept.delete(path);
}

function unkept(path) {
  for (const k of [...kept.keys()]) if (k === path || k.startsWith(path + "/")) kept.delete(k);
}

async function removePath(path) {
  try { const [d, name] = await folderOf(path, false); await d.removeEntry(name, { recursive: true }); }
  catch (e) { if (e.name !== "NotFoundError" && e.name !== "TypeMismatchError") throw e; }
}

async function flush() {
  const t = w.take(!!opfs);
  if (opfs) for (const f of t.persist) {
    try {
      if (f.dir) await folderOf(f.path + "/x", true);
      else if (f.bytes) written(f.path, await writeFile(f.path, f.bytes), f.bytes.length);
      else { await removePath(f.path); unkept(f.path); }
    } catch (e) { console.warn("opfs", f.path, e); }
  }
  if (ready && t.page.length) sendFiles(t.page);
}

function sendFiles(files) {

  for (let i = 0; i < files.length; i += 200) {
    const batch = files.slice(i, i + 200);
    post({ t: "files", files: batch }, batch.filter((f) => f.bytes).map((f) => f.bytes.buffer));
  }
}

function status(extra = {}) {
  post({ t: "status", states: w.states(), opened: w.opened(), listed: w.listed(), ...(account ? { user: JSON.stringify(account.user), usage: JSON.stringify(account.usage), libraries: JSON.stringify(account.libraries) } : {}), ...extra });
}

async function handle(m) {
  switch (m.t) {
    case "hello": return start(m.library);
    case "edits": {
      w.apply(m.files);
      await flush();
      const touched = new Set();
      for (const f of m.files) for (const o of JSON.parse(w.opened())) if (f.path.startsWith(o.path + "/")) touched.add(o.id);
      for (const id of touched) edited(id);
      return;
    }
    case "ack": return w.ack(m.gen);
    case "now": for (const id of ids(m.id)) await sync(id, false); return;
    case "focus": for (const id of ids()) await sync(id, false); return refreshAccount();
    case "account": return refreshAccount();
    case "open": return openLibrary(m.library, m.made ? JSON.parse(m.made) : null);
    case "close": {
      const s = libs.get(m.id); if (s) { stopLive(s); clearTimeout(s.timer); clearTimeout(s.retry); libs.delete(m.id); }
      unqueue(m.id);
      w.close(m.id); await flush(); return status();
    }
    case "sign_out": return forget();
    case "export_unsynced": {

      const url = URL.createObjectURL(new Blob([w.unsynced_zip()], { type: "application/zip" }));

      const d = new Date(), day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      return post({ t: "download", url, name: `Kiku — not uploaded ${day}.zip` });
    }
    case "req": return request(m);
    case "rename": {

      const r = JSON.parse(w.rename(m.id, m.to, m.name));
      if (r.error) { console.warn("rename", m.id, r.error.message); return; }
      await moveKept(r.from, r.to);
      post({ t: "renamed", id: m.id, from: r.from, to: r.to });
      return status();
    }
  }
}

async function moveKept(from, to) {
  if (!opfs || from === to) return;
  for (const [k, f] of [...kept]) if (k.startsWith(from + "/")) kept.set(to + k.slice(from.length), f);
  for (const d of w.dirs_under(to)) { try { await folderOf(d + "/x", true); } catch (e) { console.warn("opfs", d, e); } }
  for (const p of w.files_under(to)) {
    const bytes = w.file(p);
    if (!bytes) continue;
    try { written(p, await writeFile(p, bytes), bytes.length); } catch (e) { console.warn("opfs", p, e); }
  }
  await removePath(from);
  for (const k of [...kept.keys()]) if (k === from || k.startsWith(from + "/")) kept.delete(k);
}

async function followNames() {
  if (!account) return;
  for (const m of JSON.parse(w.follow_names(JSON.stringify(account.libraries)))) {
    await moveKept(m.from, m.to);
    if (ready) post({ t: "renamed", id: m.id, from: m.from, to: m.to });
  }
}

const ids = (id) => (id ? [id] : [...libs.keys()]);

async function forget() {
  for (const s of libs.values()) { stopLive(s); clearTimeout(s.timer); clearTimeout(s.retry); }
  libs.clear();
  queue.length = 0;
  w.forget_all();
  w.take(false);
  kept.clear();

  if (opfs) { try { await clearExcept(opfs, "", w.device_file); } catch (e) { console.warn("opfs clear", e); } }
  return post({ t: "forgotten" });
}

async function clearExcept(dir, prefix, keep) {
  const entries = [];
  for await (const e of dir.entries()) entries.push(e);
  for (const [name, h] of entries) {
    const path = `${prefix}/${name}`;
    if (path === keep) continue;
    if (h.kind === "directory" && keep.startsWith(path + "/")) await clearExcept(h, path, keep);
    else await dir.removeEntry(name, { recursive: true });
  }
}

async function expired() {
  signedOut = true;
  if (stale) return;
  for (const s of libs.values()) { stopLive(s); clearTimeout(s.timer); clearTimeout(s.retry); }
  if (!w.had_account) return post({ t: "signed_out" });
  stale = true;
  const left = JSON.parse(w.unsynced());
  if (!left.length) return forget();
  post({ t: "signed_out" });
  post({ t: "stale", files: left });
}

async function request(m) {
  const reply = (ok, value, error) => post({ t: "res", id: m.id, ok, value, error }, value instanceof Uint8Array ? [value.buffer] : []);
  try {
    const [a, b, c] = m.args;
    let value;
    if (m.op === "history") { value = w.history(a, b); const v = JSON.parse(value); if (v.error) throw new Error(v.error.message); }
    else if (m.op === "version") value = w.version(a, b);
    else if (m.op === "version_at") value = w.version_at(a, b, c);
    else if (m.op === "remove") {
      const r = JSON.parse(w.remove(a)); if (r.error) throw new Error(r.error.message);
      const s = libs.get(a); if (s) { stopLive(s); libs.delete(a); }
      unqueue(a);
      await flush(); await refreshAccount(); status(); value = true;
    } else throw new Error(`no such request ${m.op}`);
    reply(true, value);
  } catch (e) { reply(false, undefined, String(e.message ?? e)); }
}

async function start(requested) {
  await init({ module_or_path: new URL("./quiet_sync_bg.wasm", import.meta.url) });
  let n = 0;
  try {
    const root = await navigator.storage.getDirectory();
    opfs = await root.getDirectoryHandle(ROOT, { create: true });

    navigator.storage.persist?.().catch(() => {});
    n = await loadAll();
  } catch (e) { console.warn("no OPFS: folders are kept in memory only", e); opfs = null; }
  w = new QuietSync(location.origin, deviceName(), TAB);

  w.tidy();

  if (n) open_window(true);
  const b = JSON.parse(w.boot());
  if (b.error) {

    if (b.error.kind === "auth") signedOut = true;
    else if (b.error.kind !== "offline") return post({ t: "fatal", message: `Your folders couldn't be loaded: ${b.error.message}` });
  } else { account = { user: b.user, usage: b.usage, libraries: b.libraries }; await followNames(); }

  const opened = JSON.parse(w.opened());
  const want = account ? (requested ? account.libraries.filter((l) => l.id === requested) : opened.length ? [] : account.libraries) : [];
  const fresh = [];
  for (const l of want) {
    if (opened.some((o) => o.id === l.id)) continue;
    const r = JSON.parse(w.open(JSON.stringify(l)));
    if (r.opened) fresh.push(r.opened);
  }
  await flush();

  if (fresh.length) post({ t: "fetching", ids: fresh.map((o) => o.id) });
  if (!ready) open_window(false);
  else status(signedOut ? { signed_out: true } : {});
  if (signedOut) return expired();
  for (const o of fresh) fetching.add(o.id);

  for (const o of JSON.parse(w.opened())) { live(o.id, lib(o.id)); enqueue(o.id); }
  setInterval(() => later(async () => { for (const id of libs.keys()) await sync(id, false); }), FULL);
}

function open_window(early) {
  sendFiles(w.all(!!opfs));
  post({ t: "ready", early, signed_out: signedOut, user: account ? JSON.stringify(account.user) : null, usage: account ? JSON.stringify(account.usage) : null, libraries: account ? JSON.stringify(account.libraries) : null, opened: w.opened(), listed: w.listed(), states: w.states(), device: JSON.stringify({ id: w.device_id, name: w.device_name }) });
  ready = true;
}

async function openLibrary(id, made) {
  if (made && account && !account.libraries.some((x) => x.id === made.id)) account.libraries.push(made);
  const l = account?.libraries.find((x) => x.id === id);
  if (!l) return;
  const r = JSON.parse(w.open(JSON.stringify(l)));
  if (!r.opened) return;
  status();
  live(l.id, lib(l.id));
  enqueue(l.id);
}

async function refreshAccount() {
  const a = JSON.parse(w.account());
  if (a.error) { if (a.error.kind === "auth") await expired(); return; }
  account = { ...(account ?? {}), usage: a.usage, libraries: a.libraries };
  await followNames();
  status();
}

function lib(id) {
  let s = libs.get(id);
  if (!s) libs.set(id, (s = { first: 0, last: 0, timer: 0, retry: 0, ws: null, backoff: 1000, polled: 0, closing: false }));
  return s;
}

function edited(id) {
  const s = lib(id), now = Date.now();
  if (!s.first) s.first = now;
  s.last = now;
  clearTimeout(s.timer);
  s.timer = setTimeout(() => later(() => sync(id, true)), Math.max(0, Math.min(s.last + QUIET, s.first + MOST) - now));
}

async function sync(id, edit, quiet = false) {
  if (signedOut) return;
  const s = lib(id);
  clearTimeout(s.timer); clearTimeout(s.retry);
  s.first = s.last = 0;
  if (!edit) await ahead(id);
  const r = JSON.parse(w.sync(id, edit, STEP, (state) => post({ t: "state", id, state })));
  await flush();
  if (fetching.delete(id)) post({ t: "fetched", id });
  if (r.signed_out) return expired();
  if (r.more) enqueue(id);
  if (r.retry_in != null) s.retry = setTimeout(() => later(() => sync(id, false)), Math.max(1000, r.retry_in));
  if (!quiet || ready) status();
  return r;
}

async function ahead(id) {
  let plan;
  try { plan = JSON.parse(w.ahead(id, AHEAD_BYTES)); } catch { return; }
  if (!plan.groups?.length) return;
  const queue = plan.groups.slice();
  const one = async () => {
    for (let g; (g = queue.shift()); ) {
      try {

        const body = await fetchAll(plan.url, { method: "POST", headers: plan.headers, body: JSON.stringify({ shas: g }) }, STALL);
        if (!body || w.take_ahead(body) < 0) return;
      } catch { return; }
    }
  };
  await Promise.all(Array.from({ length: Math.min(AHEAD, queue.length) }, one));
}

const size = (id) => account?.libraries.find((l) => l.id === id)?.bytes ?? 0;

function enqueue(id) {
  if (!queue.includes(id)) { queue.push(id); queue.sort((a, b) => size(a) - size(b)); }
  if (stepping) return;
  stepping = true;
  later(async () => {
    stepping = false;
    const next = queue.shift();
    if (next && libs.has(next)) await sync(next, false);
    if (queue.length) enqueue(queue[0]);
  });
}

function unqueue(id) { const i = queue.indexOf(id); if (i >= 0) queue.splice(i, 1); fetching.delete(id); }

function live(id, s) {

  if (s.ws || !libs.has(id) || signedOut) return;
  const url = `${location.origin.replace(/^http/, "ws")}/v1/libraries/${id}/live?protocol=1&device=${encodeURIComponent(`${w.device_id}-${TAB}`)}`;
  const ws = new WebSocket(url);
  s.ws = ws;
  let ping = 0, opened = false;
  ws.onopen = () => { opened = true; s.backoff = 1000; ping = setInterval(() => { try { ws.send(JSON.stringify({ type: "ping" })); } catch {} }, PING); };
  ws.onmessage = (e) => { try { if (JSON.parse(e.data).type === "head") later(() => sync(id, false)); } catch {} };
  ws.onclose = (e) => {
    clearInterval(ping);
    if (s.ws !== ws) return;
    s.ws = null;
    if (!libs.has(id) || s.closing) return;

    if (e.code === 4401 || !opened) later(refreshAccount);

    const poll = setInterval(() => later(() => (signedOut ? clearInterval(poll) : sync(id, false))), POLL);
    setTimeout(() => { clearInterval(poll); live(id, s); }, s.backoff);
    s.backoff = Math.min(s.backoff * 2, MAX_BACKOFF);
  };
}

function stopLive(s) { s.closing = true; if (s.ws) { const ws = s.ws; s.ws = null; ws.close(); } }
