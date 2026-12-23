const shell = "waypoint-shell-__BUILD__";
const games = "waypoint-games-__BUILD__";
const sprites = "waypoint-sprites-v1";
const assets = ["/", "/style.css", "/app.js", "/offline.js", "/devices.js", "/save-files.js", "/app.wasm",
  "/showdown-bridge.mjs", "/showdown-calc.mjs",
  "/pokemon-icons-v6.png", "/badges-v2.png", "/trainer-portraits.png",
  "/category-physical.png", "/category-special.png", "/category-status.png",
  "/manifest.webmanifest", "/icon-192.png", "/icon-512.png"];

self.addEventListener("install", event => event.waitUntil((async () => {
  const cache = await caches.open(shell);
  await cache.addAll(assets);
  const catalogs = await caches.open(games);
  await catalogs.add("/api/games");
  const list = await (await catalogs.match("/api/games")).json();
  for (let index = 0; index < list.length; index += 6) {
    await Promise.allSettled(list.slice(index, index + 6).map(game =>
      catalogs.add(`/api/games/${encodeURIComponent(game.id)}`)));
  }
})()));

self.addEventListener("activate", event => event.waitUntil((async () => {
  const obsolete = (await caches.keys()).filter(key =>
    ["waypoint-shell-", "waypoint-games-"].some(prefix => key.startsWith(prefix))
      && key !== shell && key !== games);
  await Promise.all(obsolete.map(key => caches.delete(key)));
  await clients.claim();
})()));

async function cacheFirst(request, name, key = request) {
  const cache = await caches.open(name);
  return await cache.match(key) || fetch(request);
}

async function cachedCatalog(request) {
  const cache = await caches.open(games);
  const saved = await cache.match(request);
  if (saved) return saved;
  const result = await fetch(request);
  if (result.ok) {
    try { await cache.put(request, result.clone()); } catch { /* The fetched catalog still works if storage is full. */ }
  }
  return result;
}

async function cacheSprite(request) {
  const cache = await caches.open(sprites);
  const saved = await cache.match(request);
  if (saved) return saved;
  const result = await fetch(request);
  if (result.ok || result.type === "opaque") {
    try {
      const previous = await cache.keys();
      if (previous.length >= 80) await cache.delete(previous[0]);
      await cache.put(request, result.clone());
    } catch {
      // Browsers can restrict the quota for third-party image responses.
    }
  }
  return result;
}

self.addEventListener("fetch", event => {
  const request = event.request;
  if (request.method !== "GET") return;
  const {origin, pathname, protocol} = new URL(request.url);
  if (origin === self.location.origin) {
    if (request.mode === "navigate" && (pathname === "/" || pathname.startsWith("/overlay/"))) {
      event.respondWith(cacheFirst(request, shell, "/"));
    } else if (assets.includes(pathname)) {
      event.respondWith(cacheFirst(request, shell, pathname));
    } else if (pathname === "/api/games" || pathname.startsWith("/api/games/")) {
      event.respondWith(cachedCatalog(request));
    }
  } else if (request.destination === "image" && protocol === "https:") {
    event.respondWith(cacheSprite(request));
  }
});
