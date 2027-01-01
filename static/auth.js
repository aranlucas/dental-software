'use strict';
(() => {
  let epoch = 0;
  let token = '', staff = null, firstLogin = true, resolveReady;
  window.enamelAuthReady = new Promise(resolve => { resolveReady = resolve; });
  Object.defineProperty(window, 'enamelSessionEpoch', { get: () => epoch });
  Object.defineProperty(window, 'enamelSessionToken', { get: () => token });
  Object.defineProperty(window, 'enamelStaff', { get: () => staff });
  const local = new URL(window.location.href);
  const transport = window.fetch.bind(window);
  window.fetch = async (resource, options = {}) => {
    const url = new URL(typeof resource === 'string' || resource instanceof URL ? resource : resource.url, location.href);
    if (url.protocol !== local.protocol || url.host !== local.host || !url.pathname.startsWith('/api/')) return transport(resource, options);
    const headers = new Headers(options.headers || (resource instanceof Request ? resource.headers : undefined));
    if (token) headers.set('Authorization', `Bearer ${token}`);
    const requestEpoch = epoch;
    const response = await transport(resource, { ...options, headers });
    if (requestEpoch === epoch && response.status === 401 && !['/api/auth/login', '/api/auth/bootstrap'].includes(url.pathname)) resetSession('Your session ended. Sign in again.');
    return response;
  };
  const screen = document.createElement('section');
  screen.id = 'auth-screen';
  screen.innerHTML = '<div class="auth-card"><div class="brand">e<span>enamel<small>PRACTICE OS</small></span></div><h1 id="auth-title">Sign in</h1><p id="auth-description" class="muted">Your local practice workspace.</p><form id="auth-form"><label>Username<input name="username" autocomplete="username" required maxlength="100"></label><label id="auth-display-label" hidden>Display name<input name="display_name" autocomplete="name" maxlength="150"></label><label>Password<input name="password" type="password" autocomplete="current-password" required maxlength="256"></label><label id="auth-code-label" hidden>Authenticator or recovery code<input name="factor_code" autocomplete="one-time-code" autocapitalize="none" spellcheck="false" maxlength="80" disabled></label><p id="auth-error" role="alert"></p><button type="submit">Sign in</button><button type="button" class="secondary" id="auth-back" hidden>Use a different account</button></form><p class="muted">Development workspace · Fictional data only</p></div>';
  document.body.append(screen);
  let bootstrap = false;

  const loginForm = screen.querySelector('#auth-form');
  const back = screen.querySelector('#auth-back');
  const code = loginForm.elements.factor_code;
  let codeTimer, loginAttempt = 0;
  function challenge(active) {
    clearTimeout(codeTimer);
    loginForm.elements.username.parentElement.hidden = active;
    loginForm.elements.password.parentElement.hidden = active;
    code.parentElement.hidden = !active;
    code.disabled = !active;
    code.required = active;
    code.value = '';
    back.hidden = !active;
    if (!bootstrap) {
      screen.querySelector('#auth-title').textContent = active ? 'Verify your sign-in' : 'Sign in';
      screen.querySelector('#auth-description').textContent = active
        ? 'Enter the six-digit code from your authenticator app or an unused recovery code. Each code works once.'
        : 'Your local practice workspace.';
      loginForm.querySelector('button[type=submit]').textContent = active ? 'Verify code' : 'Sign in';
    }
    if (active) {
      screen.querySelector('#auth-error').textContent = '';
      code.focus();
      codeTimer = setTimeout(() => showLogin('The code prompt expired. Sign in again.'), 120000);
    } else {
      loginForm.elements.password.value = '';
    }
  }
  back.addEventListener('click', () => {
    loginForm.reset();
    showLogin();
    loginForm.elements.username.focus();
  });
   function showLogin(message = '') {
    loginAttempt++;
    challenge(false);
    document.body.classList.add('auth-locked');
    screen.hidden = false;
    document.querySelector('#dialog')?.close();
    document.querySelector('#auth-error').textContent = message;
    document.querySelector('#auth-form [name=password]').value = '';
  }
  function resetSession(message = '') {
    epoch++; token = ''; staff = null;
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
  window.enamelLogout = async (message = '') => {
    // The request captures this session. Conceal the workspace immediately,
    // even if the transport is delayed or the server is unreachable.
    const leaving = token && fetch('/api/auth/logout', { method: 'POST' });
    const leavingEpoch = epoch;
    resetSession(message);
    try { await leaving; }
    catch {
      if (!token && epoch === leavingEpoch + 1)
        showLogin('Signed out locally. The server could not confirm revocation.');
    }
  };
  window.addEventListener('enamel-password-changed', () =>
    resetSession('Password changed. Sign in with your new password.'));
  document.querySelector('#auth-form').addEventListener('submit', async event => {
    event.preventDefault();
    const button = event.target.querySelector('button'); button.disabled = true;
    const attempt = ++loginAttempt;
    const values = Object.fromEntries(new FormData(event.target));
    try {
      const response = await fetch(bootstrap ? '/api/auth/bootstrap' : '/api/auth/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(values) });
      const result = await response.json();
      if (attempt !== loginAttempt) return;
      if (!response.ok) throw new Error(code.disabled ? result.error || 'Sign in failed.' : 'Verification failed. Check your credentials and use a fresh code. Repeated failures temporarily block sign-in.');
      if (result.factor_required) {
        challenge(true);
        return;
      }
      challenge(false);
      epoch++; token = result.token; staff = result.staff;
      bootstrap = false;
      document.querySelector('#auth-display-label').hidden = true;
      document.querySelector('#auth-form [name=display_name]').required = false;
      document.querySelector('#auth-title').textContent = 'Sign in';
      document.querySelector('#auth-description').textContent = 'Your local practice workspace.';
      document.querySelector('#auth-form [name=password]').autocomplete = 'current-password';
      button.textContent = 'Sign in';
      event.target.reset(); screen.hidden = true; document.body.classList.remove('auth-locked');
      const { idle_minutes, remaining_seconds, absolute_seconds } = result;
      window.dispatchEvent(new CustomEvent('enamel-session-start', { detail: { idle_minutes, remaining_seconds, absolute_seconds } }));
      if (firstLogin) { firstLogin = false; resolveReady(); } else window.dispatchEvent(new Event('enamel-authenticated'));
      if (result.new_recovery_codes) window.enamelFactor.replenished(result.new_recovery_codes);
      else if (result.used_recovery_code) window.dispatchEvent(new Event('enamel-recovery-used'));
    } catch (error) {
      if (attempt === loginAttempt) {
        document.querySelector('#auth-error').textContent = error.message;
        if (!code.disabled) { code.value = ''; code.focus(); }
      }
    }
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
