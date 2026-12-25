// Only for the copy on GitHub Pages, which Android installs. The page itself is
// kept on the phone, so it opens at once, and also when the internet is away.
// The TV is another address and never goes through here.

const KEPT = "remote-1";
const FILES = ["./", "remote.css", "remote.js", "inter-500.woff2", "inter-600.woff2",
  "manifest.webmanifest", "icon-192.png"];

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(KEPT).then((kept) => kept.addAll(FILES)));
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(caches.keys().then((names) =>
    Promise.all(names.filter((name) => name !== KEPT).map((name) => caches.delete(name)))));
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET" || new URL(request.url).origin !== location.origin) return;
  event.respondWith(fetch(request).then((answer) => {
    if (answer.ok) {
      const copy = answer.clone();
      event.waitUntil(caches.open(KEPT).then((kept) => kept.put(request, copy)));
    }
    return answer;
  }).catch(() => caches.match(request, { ignoreSearch: true })));
});
