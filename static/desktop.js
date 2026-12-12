'use strict';
(() => {
  const invoke = window.__TAURI__?.core?.invoke;
  if (!invoke) return;
  const browserFetch = window.fetch.bind(window);
  window.fetch = async function(resource, options = {}) {
    const url = new URL(typeof resource === 'string' ? resource : resource.url, window.location.href);
    if (!url.pathname.startsWith('/api/')) return browserFetch(resource, options);
    const method = (options.method || 'GET').toUpperCase();
    let body = null;
    if (options.body != null) {
      try { body = JSON.parse(options.body); }
      catch { throw new Error('The desktop request body must be valid JSON.'); }
    }
    try {
      const reply = await invoke('api_request', { method, path: url.pathname + url.search, body, sessionToken: new Headers(options.headers || {}).get('Authorization')?.replace(/^Bearer /, '') || null });
      return new Response(reply.status === 204 ? null : new Uint8Array(reply.body), { status: reply.status, headers: reply.headers });
    } catch (error) {
      throw new Error(typeof error === 'string' ? error : error?.message || 'The desktop service could not complete this request.');
    }
  };
  let imageUrls = [];
  window.prepareDesktopDocuments = async function(state) {
    imageUrls.forEach(url => URL.revokeObjectURL(url));
    imageUrls = [];
    await Promise.all((state.documents || []).map(async document => {
      document.download_url = document.url;
      if (!document.media_type?.startsWith('image/')) return;
      const response = await fetch(document.url);
      if (!response.ok) throw new Error('Unable to load patient image.');
      document.url = URL.createObjectURL(await response.blob());
      imageUrls.push(document.url);
    }));
  };
  document.addEventListener('click', async event => {
    const link = event.target.closest('a[data-document],a[href="/api/backup"]');
    if (!link) return;
    event.preventDefault();
    try {
      const path = await invoke(link.dataset.document ? 'save_document' : 'save_backup', link.dataset.document ? { id: Number(link.dataset.document), sessionToken: window.enamelSessionToken || null } : { sessionToken: window.enamelSessionToken || null });
      if (typeof notify === 'function') notify(path ? `Saved to ${path}` : 'Save cancelled.');
    } catch (error) {
      if (typeof notify === 'function') notify(new Error(typeof error === 'string' ? error : error?.message || 'Unable to save the file.'));
    }
  });
})();
