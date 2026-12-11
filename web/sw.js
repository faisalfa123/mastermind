// Service worker: cache the app shell only. API responses are never cached here.
const V = 'mm-v10';
const SHELL = [
  '/',
  '/style.css',
  '/app.js',
  '/three.min.js',
  '/OrbitControls.js',
  '/workers/audio.js',
  '/workers/financial.js',
  '/workers/media.js',
  '/workers/system.js',
  '/workers/webWorker.js',
  '/workerFactory.js',
  '/officeWorld.js',
  '/scene.js',
  '/pixel.ttf',
  '/manifest.webmanifest',
  '/icon-192.png',
  '/favicon.png'
];
self.addEventListener('install', e => { e.waitUntil(caches.open(V).then(c => c.addAll(SHELL))); self.skipWaiting(); });
self.addEventListener('activate', e => {
  e.waitUntil(caches.keys().then(k => Promise.all(k.filter(x => x !== V).map(x => caches.delete(x)))));
  self.clients.claim();
});
self.addEventListener('fetch', e => {
  const u = new URL(e.request.url);
  if (e.request.method !== 'GET' || u.origin !== location.origin || u.pathname.startsWith('/api/')) return;
  e.respondWith(fetch(e.request).then(r => {
    if (r.ok) { const c = r.clone(); caches.open(V).then(x => x.put(e.request, c)); }
    return r;
  }).catch(() => caches.match(e.request, { ignoreSearch: true }).then(r => r || caches.match('/'))));
});
self.addEventListener('push', e => {
  let d = {}; try { d = e.data.json(); } catch (_) {}
  e.waitUntil(self.registration.showNotification(d.title || 'Mastermind', { body: d.body || '', icon: '/icon-192.png', badge: '/favicon.png' }));
});
