window.QUIET_ASSETS = {};

window.QUIET_CLOUD = true;
window.quietErrors = [];
const err = console.error.bind(console);
console.error = (...a) => { window.quietErrors.push(a.map(String).join(" ").slice(0, 600)); err(...a); };

const A = window.QUIET_ASSETS;
const status = (t) => { document.getElementById("status").textContent = t; };
if (!("Worker" in window) || !navigator.storage?.getDirectory) status("This browser can't run Kiku. Please use a recent Chrome, Edge, Firefox or Safari.");
else start();

function start() {

  const worker = new Worker(A["sync-worker.js"], { type: "module" });
  const early = [];
  worker.onmessage = (e) => early.push(e.data);
  worker.postMessage({ t: "hello", library: new URLSearchParams(location.search).get("library") });
  window.quietSync = { worker, early };
  keepPictures();
  const bar = skeleton();
  const wasm = download(bar);
  import(A["kiku.js"])
    .then(({ default: init }) => init({ module_or_path: wasm }))
    .then(() => navigator.serviceWorker?.register("/sw.js").catch((e) => console.warn("service worker", e)))
    .catch((e) => { document.getElementById("skeleton")?.remove(); status(`This browser could not start Kiku (${e}).`); console.error(e); });
}

async function download(bar) {
  const r = await fetch(A["kiku_bg.wasm"]);
  if (!r.ok || !r.body) throw new Error(`the editor didn't download (HTTP ${r.status})`);
  let got = 0;
  const counted = r.body.pipeThrough(new TransformStream({
    transform(chunk, c) { got += chunk.byteLength; bar.style.transform = `scaleX(${Math.min(1, got / A.wasmSize)})`; c.enqueue(chunk); },

    flush() { bar.parentElement.classList.add("starting"); performance.mark("quiet-wasm"); },
  }));
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

function keepPictures() {
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => raf((t) => { cb(t); if (window.quietSnapWanted) picture(); });
}
function picture() {
  const want = window.quietSnapWanted, c = document.querySelector("canvas");
  if (window.quietNoPictures) { window.quietSnapWanted = null; return; }
  if (!c?.clientWidth) return;
  window.quietSnapWanted = null;
  const k = c.width / c.clientWidth, w = Math.round(want.side * k), h = c.height;
  const snap = { v: 1, side: want.side, foot: want.foot, dark: want.dark, dpr: k, vh: c.clientHeight };
  try {

    const probe = document.createElement("canvas"); probe.width = 48; probe.height = 30;
    const pg = probe.getContext("2d", { willReadFrequently: true });
    pg.drawImage(c, 0, 0, 48, 30);
    const thumb = pg.getImageData(0, 0, 48, 30).data;
    let ink = false; for (let i = 3; i < thumb.length; i += 4) if (thumb[i]) { ink = true; break; }
    if (!ink) { window.quietSnapWanted = want; return; }
    if (want.full) fullPicture(c, k, want.dark, thumb);
    if (!want.side_too) return;
    if (w) {
      const o = document.createElement("canvas"); o.width = w; o.height = h;
      o.getContext("2d").drawImage(c, 0, 0, w, h, 0, 0, w, h);
      snap.url = o.toDataURL("image/webp", 0.92);
    }
    if (!window.quietNoPictures) localStorage.setItem("quiet.snap", JSON.stringify(snap));
  } catch (e) { console.warn("sidebar picture", e); }
}

let lastThumb = null, encoding = false;
function fullPicture(c, k, dark, thumb) {
  if (encoding || typeof OffscreenCanvas === "undefined") return;
  if (lastThumb && lastThumb.length === thumb.length) { let d = 0; for (let i = 0; i < thumb.length; i++) d += Math.abs(thumb[i] - lastThumb[i]); if (d < 600) return; }
  lastThumb = thumb;
  const o = new OffscreenCanvas(c.width, c.height);
  o.getContext("2d").drawImage(c, 0, 0);
  const meta = { v: 1, w: c.clientWidth, h: c.clientHeight, dpr: k, dark };
  encoding = true;

  const s = k > 1.5 ? 0.6 : 1, small = new OffscreenCanvas(Math.round(c.width * s), Math.round(c.height * s));
  const g = small.getContext("2d"); g.imageSmoothingQuality = "high"; g.drawImage(o, 0, 0, small.width, small.height);
  small.convertToBlob({ type: "image/webp", quality: 0.82 })
    .then((b) => new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = no; r.readAsDataURL(b); }))
    .then((url) => { if (!window.quietNoPictures && String(url).startsWith("data:image/webp")) try { localStorage.setItem("quiet.full", JSON.stringify({ ...meta, url })); } catch { localStorage.removeItem("quiet.full"); } })
    .catch((e) => console.warn("window picture", e))
    .finally(() => { encoding = false; });
}

function skeleton() {
  let shell = {}, snap = null;
  try { shell = JSON.parse(localStorage.getItem("quiet.shell") || "{}"); snap = JSON.parse(localStorage.getItem("quiet.snap") || "null"); } catch {}
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };

  for (const [f, wt] of [["Regular", 400], ["Medium", 500], ["SemiBold", 600]]) if (A[`fonts/Inter-${f}.ttf`]) {
    const face = new FontFace("QuietInter", `url(${A[`fonts/Inter-${f}.ttf`]})`, { weight: String(wt) }); document.fonts.add(face); face.load().catch(() => {});
  }
  const root = el("div", "sk"); root.id = "skeleton";
  const dark0 = matchMedia("(prefers-color-scheme: dark)").matches;

  let full = null;
  try { full = JSON.parse(localStorage.getItem("quiet.full") || "null"); } catch {}
  if (full?.v === 1 && full.w === innerWidth && full.h === innerHeight && Math.abs(full.dpr - devicePixelRatio) < 0.01 && full.dark === dark0 && String(full.url).startsWith("data:image/webp")) {
    root.classList.add("full");
    const img = el("img"); img.alt = ""; img.setAttribute("elementtiming", "quiet-picture"); img.src = full.url; img.decoding = "sync";
    const track = el("div", "track"), bar = el("i"); track.append(bar);
    root.append(img, track);
    document.body.prepend(root);
    performance.mark("quiet-picture");
    window.quietDrawn = () => { window.quietDrawn = null; root.remove(); };
    return bar;
  }
  const side = el("div", "side");
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;

  const fits = snap?.v === 1 && snap.dark === dark && Math.abs(snap.dpr - devicePixelRatio) < 0.01 && innerWidth > 640
    && Math.min(800, Math.max(240, innerWidth - 540)) >= snap.side;
  if (fits && !snap.side) side.style.display = "none";
  else if (fits && snap.url) {
    side.classList.add("pic"); side.style.width = `${snap.side}px`;

    const top = el("div"), bottom = el("div");
    for (const [d, pos] of [[top, "top"], [bottom, "bottom"]]) Object.assign(d.style, { backgroundImage: `url(${snap.url})`, backgroundSize: `${snap.side}px ${snap.vh}px`, backgroundPosition: `left ${pos}` });
    top.style.height = `calc(100% - ${snap.foot}px)`; top.style.maxHeight = `${snap.vh - snap.foot}px`; bottom.style.height = `${snap.foot}px`; bottom.style.marginTop = "auto";
    side.append(top, bottom);
  } else {
    const head = el("div", "head"); head.append(el("span"), el("span")); side.append(head);
    const folders = (shell.folders || []).slice(0, 30);
    if (folders.length) for (const f of folders) { const r = el("div", "folder"); r.append(el("span", "name", String(f)), el("i")); side.append(r); }
    else for (const w of [62, 48, 70, 55, 40]) { const g = el("div", "row"); g.append(el("span")); g.lastChild.style.width = `${w}%`; side.append(g); }

    const u = shell.user, who = u?.name || u?.email;
    const foot = el("div", "foot");
    if (who) {
      const av = el("span", "avatar", who.trim().charAt(0).toUpperCase());
      if (typeof u.picture === "string" && u.picture.startsWith("https://")) { const i = el("img"); i.alt = ""; i.src = u.picture; i.onerror = () => i.remove(); av.append(i); }
      const text = el("span", "who"); text.append(el("span", "name", who));
      if (u.name && u.email && u.name !== u.email) text.append(el("span", "email", u.email));
      foot.append(av, text, el("span", "ud"));
    } else if (shell.signin) foot.append(el("span", "person"), el("span", "name", String(shell.signin)));
    else foot.append(el("span", "avatar blank"), el("span", "bar"));
    side.append(foot);
  }
  const note = el("div", "note");
  const page = el("div", "page");
  page.append(el("span", "title"));
  for (const w of [92, 86, 95, 60, 0, 88, 91, 74]) { const l = el("span", w ? "line" : "gap"); if (w) l.style.width = `${w}%`; page.append(l); }
  const track = el("div", "track"), bar = el("i");
  track.append(bar);
  note.append(track, page);
  root.append(side, note);
  document.body.prepend(root);

  window.quietDrawn = () => {
    window.quietDrawn = null;
    side.style.visibility = "hidden";
    root.id = "skeleton-out";
    root.classList.add("out");
    setTimeout(() => root.remove(), 320);
  };
  return bar;
}
