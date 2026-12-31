// Answers the requests of the demos to other hosts with local files, so that nothing leaves this machine.

addEventListener('install', () => skipWaiting());
addEventListener('activate', (event) => event.waitUntil(clients.claim()));
addEventListener('fetch', (event) => {
    const { url, headers } = event.request;
    if (new URL(url).origin === location.origin) return;
    const range = headers.get('range');
    event.respondWith(fetch(`/remote/${encodeURIComponent(url)}`, { headers: range ? { range } : {} }));
});
