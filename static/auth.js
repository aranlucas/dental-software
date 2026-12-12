'use strict';
(() => {
  let epoch = 0;
  let token = '', staff = null, firstLogin = true, resolveReady;
  let urls = [];
  window.enamelAuthReady = new Promise(resolve => { resolveReady = resolve; });
  Object.defineProperty(window, 'enamelSessionEpoch', { get: () => epoch });
  Object.defineProperty(window, 'enamelSessionToken', { get: () => token });
  Object.defineProperty(window, 'enamelStaff', { get: () => staff });
  const transport = window.fetch.bind(window);
  window.fetch = async (resource, options = {}) => {
    const url = new URL(typeof resource === 'string' ? resource : resource.url, location.href);
    if (!url.pathname.startsWith('/api/')) return transport(resource, options);
    const headers = new Headers(options.headers || (resource instanceof Request ? resource.headers : undefined));
    if (token) headers.set('Authorization', `Bearer ${token}`);
    const requestEpoch = epoch;
    const response = await transport(resource, { ...options, headers });
    if (requestEpoch === epoch && response.status === 401 && !['/api/auth/login', '/api/auth/bootstrap'].includes(url.pathname)) resetSession('Your session ended. Sign in again.');
    return response;
  };
  const screen = document.createElement('section');
  screen.id = 'auth-screen';
  screen.innerHTML = '<div class="auth-card"><div class="brand">e<span>enamel<small>PRACTICE OS</small></span></div><h1 id="auth-title">Sign in</h1><p id="auth-description" class="muted">Your local practice workspace.</p><form id="auth-form"><label>Username<input name="username" autocomplete="username" required maxlength="100"></label><label id="auth-display-label" hidden>Display name<input name="display_name" autocomplete="name" maxlength="150"></label><label>Password<input name="password" type="password" autocomplete="current-password" required maxlength="256"></label><p id="auth-error" role="alert"></p><button type="submit">Sign in</button></form><p class="muted">Development workspace · Fictional data only</p></div>';
  document.body.append(screen);
  let bootstrap = false;
  function showLogin(message = '') {
    document.body.classList.add('auth-locked');
    screen.hidden = false;
    document.querySelector('#dialog')?.close();
    document.querySelector('#auth-error').textContent = message;
    document.querySelector('#auth-form [name=password]').value = '';
  }
  function resetSession(message = '') {
    epoch++; token = ''; staff = null;
    urls.forEach(url => URL.revokeObjectURL(url)); urls = [];
    document.querySelector('#content').replaceChildren();
    document.querySelector('#fields').replaceChildren();
    document.querySelector('#dialog-title').textContent = '';
    document.querySelector('#form-error').textContent = '';
    document.querySelector('#notice').textContent = '';
    document.querySelector('#title').textContent = 'Schedule';
    document.querySelector('#patient-select').replaceChildren();
    document.querySelector('nav').replaceChildren();
    window.dispatchEvent(new Event('enamel-logout'));
    showLogin(message);
  }
  window.enamelLogout = async () => {
    try { await fetch('/api/auth/logout', { method: 'POST' }); } finally { resetSession(); }
  };
  window.prepareDesktopDocuments = async state => {
    const requestEpoch = epoch;
    urls.forEach(url => URL.revokeObjectURL(url)); urls = [];
    await Promise.all((state.documents || []).map(async document => {
      document.download_url = document.url;
      if (!document.media_type?.startsWith('image/')) return;
      const response = await fetch(document.url);
      if (!response.ok) throw new Error('Unable to load patient image.');
      const blob = await response.blob();
      if (requestEpoch !== epoch) return;
      document.url = URL.createObjectURL(blob); urls.push(document.url);
    }));
  };
  document.querySelector('#auth-form').addEventListener('submit', async event => {
    event.preventDefault();
    const button = event.target.querySelector('button'); button.disabled = true;
    const values = Object.fromEntries(new FormData(event.target));
    try {
      const response = await fetch(bootstrap ? '/api/auth/bootstrap' : '/api/auth/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(values) });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error || 'Sign in failed.');
      epoch++; token = result.token; staff = result.staff;
      bootstrap = false;
      document.querySelector('#auth-display-label').hidden = true;
      document.querySelector('#auth-form [name=display_name]').required = false;
      document.querySelector('#auth-title').textContent = 'Sign in';
      button.textContent = 'Sign in';
      event.target.reset(); screen.hidden = true; document.body.classList.remove('auth-locked');
      if (firstLogin) { firstLogin = false; resolveReady(); } else window.dispatchEvent(new Event('enamel-authenticated'));
    } catch (error) { document.querySelector('#auth-error').textContent = error.message; }
    finally { button.disabled = false; }
  });
  document.addEventListener('click', async event => {
    if (window.__TAURI__) return;
    const link = event.target.closest('a[data-document],a[href="/api/backup"]');
    if (!link) return;
    event.preventDefault();
    try {
      const response = await fetch(link.getAttribute('href'));
      if (!response.ok) throw new Error('Unable to download the file.');
      const url = URL.createObjectURL(await response.blob()), download = document.createElement('a');
      download.href = url; download.download = link.dataset.document ? (link.dataset.filename || link.textContent.trim()) : 'enamel-backup.sqlite3';
      download.click(); setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (error) { if (typeof notify === 'function') notify(error); }
  });
  showLogin();
  fetch('/api/auth/status').then(async response => {
    if (!response.ok) throw new Error('Unable to reach the local authentication service.');
    const status = await response.json(); bootstrap = status.bootstrap_required;
    if (bootstrap) {
      document.querySelector('#auth-title').textContent = 'Set up your workspace';
      document.querySelector('#auth-description').textContent = 'Create the first administrator. Choose a password of at least 12 characters.';
      document.querySelector('#auth-display-label').hidden = false;
      document.querySelector('#auth-form [name=display_name]').required = true;
      document.querySelector('#auth-form [name=password]').minLength = 12;
      document.querySelector('#auth-form [name=password]').autocomplete = 'new-password';
      document.querySelector('#auth-form button').textContent = 'Create administrator';
    }
  }).catch(error => { document.querySelector('#auth-error').textContent = error.message; });
})();
