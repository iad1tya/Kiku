const BUILD = "__BUILD__";
const FILES = __FILES__;
const SHELL = "quiet-shell", KEEP = `quiet-a-${BUILD}`;

self.addEventListener("install", (e) => {

  e.waitUntil(Promise.all([
    caches.open(KEEP).then((c) => Promise.all(FILES.map(async (f) => {
      if (await c.match(f)) return;
      const r = await fetch(f);
      if (r.ok) await c.put(f, r);
    }))),
    caches.open(SHELL).then(async (c) => {
      const r = await fetch("/", { cache: "no-store" });
      if (r.ok && r.headers.get("X-Kiku-Shell")) await c.put("/", r);
    }).catch(() => {}),
  ]));
});

self.addEventListener("activate", (e) => {
  e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k.startsWith("quiet-a-") && k !== KEEP).map((k) => caches.delete(k)))));
});

self.addEventListener("fetch", (e) => {
  const r = e.request, u = new URL(r.url);
  if (u.origin !== location.origin || r.method !== "GET") return;

  if (r.mode === "navigate" && u.pathname === "/" && !["msg", "error", "next"].some((k) => u.searchParams.has(k))) return e.respondWith(page(e));
  if (u.pathname.startsWith("/a/") || u.pathname.startsWith("/z/")) return e.respondWith(file(e));
  if (u.pathname.startsWith("/view/")) return e.respondWith(view(e));
});

const VIEW = "quiet-view", VIEW_KEPT = 30 * 60 * 1000;

async function view(e) {
  const c = await caches.open(VIEW);

  e.waitUntil(c.keys().then((ks) => Promise.all(ks.filter((k) => Date.now() - parseInt(new URL(k.url).pathname.split("/")[2], 10) > VIEW_KEPT).map((k) => c.delete(k)))));
  return (await c.match(e.request)) || new Response("This file is no longer open here: open it again from Kiku.", { status: 404, headers: { "Content-Type": "text/plain; charset=utf-8" } });
}

async function page(e) {
  const c = await caches.open(SHELL);
  const kept = await c.match("/");
  const fresh = fetch(e.request).then(async (r) => {
    if (r.ok && r.headers.get("X-Kiku-Shell")) await c.put("/", r.clone());
    else if (r.status < 500) await c.delete("/");
    return r;
  });
  if (!kept) return fresh;
  e.waitUntil(fresh.catch(() => {}));
  return kept;
}

async function file(e) {
  const kept = await caches.match(e.request);
  if (kept) return kept;
  const r = await fetch(e.request);
  if (r.ok) { const copy = r.clone(); e.waitUntil(caches.open(KEEP).then((c) => c.put(e.request, copy))); }
  return r;
}
