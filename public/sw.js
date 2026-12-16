// Front-office service worker. It caches the offline page and nothing else: hashed
// assets already have an immutable HTTP cache, and pages or API data may be private.
// Bump the version when offline.html changes.
const PREFIX = "front-office-";
const CACHE = PREFIX + "v1";
const OFFLINE = "/offline.html";
const PAGES = /^\/(fr|en)(\/|$)/;

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((cache) => cache.add(OFFLINE)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((names) => Promise.all(names.filter((name) => name.startsWith(PREFIX) && name !== CACHE).map((name) => caches.delete(name))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  if (event.request.mode !== "navigate" || !PAGES.test(new URL(event.request.url).pathname)) return;
  event.respondWith(fetch(event.request).catch(() => caches.match(OFFLINE)));
});
