// MakerLaser phone remote.
//
// This file is served by the existing MakerLaser HTTP server on the same origin as the API.
// It never talks to FluidNC and it never builds G-code: every action is one of the small,
// authenticated Phase 2 routes. The access token arrives in the URL fragment, so it is never
// sent in the HTTP request line.

export const EXPIRED_MESSAGE =
  'This Send to Laser session has expired. Scan the new QR code in MakerLaser.';
export const JOG_STEPS = [0.1, 1, 10, 50];
export const JOG_FEED = 2000;

const TOKEN_KEY = 'makerlaser.send.token';
const POLL_MS = 1000;

export function tokenFromHash(hash) {
  if (typeof hash !== 'string' || hash.length < 2) return '';
  try {
    const value = new URLSearchParams(hash.replace(/^#/, '')).get('token');
    return value ? value.trim() : '';
  } catch {
    return '';
  }
}

export function hashWithoutToken(hash) {
  if (typeof hash !== 'string' || hash.length < 2) return '';
  try {
    const params = new URLSearchParams(hash.replace(/^#/, ''));
    params.delete('token');
    const rest = params.toString();
    return rest ? `#${rest}` : '';
  } catch {
    return hash;
  }
}

export function loadToken(storage) {
  try {
    return storage && typeof storage.getItem === 'function' ? storage.getItem(TOKEN_KEY) || '' : '';
  } catch {
    return '';
  }
}

export function saveToken(storage, token) {
  try {
    if (storage && typeof storage.setItem === 'function') storage.setItem(TOKEN_KEY, token);
  } catch {
    // The token still lives in memory for this page load.
  }
}

export function clearToken(storage) {
  try {
    if (storage && typeof storage.removeItem === 'function') storage.removeItem(TOKEN_KEY);
  } catch {
    // Nothing else to clear.
  }
}

export function authHeaders(token) {
  return token ? { Authorization: `Bearer ${token}` } : {};
}

export function jogMove(step, dx, dy) {
  return { dx: step * dx, dy: step * dy, feed: JOG_FEED };
}

export function controlAvailability({
  expired,
  networkError,
  working,
  connected,
  busy,
  jobRunning,
  canJog,
  canFrame,
  canStart,
}) {
  const idle = !expired && !networkError && !working && connected && !busy && !jobRunning;
  return {
    jog: idle && canJog === true,
    frame: idle && canFrame === true,
    start: idle && canStart === true,
    // Stop stays reachable until the session itself expires, even while reconnecting.
    stop: !expired,
  };
}

export function createStartGate(start) {
  let armed = false;
  return {
    arm() {
      armed = true;
    },
    cancel() {
      armed = false;
    },
    async confirm() {
      if (!armed) return null;
      armed = false;
      return start();
    },
    isArmed() {
      return armed;
    },
  };
}

export function createPollLoop({
  intervalMs = POLL_MS,
  run,
  setTimer = setTimeout,
  clearTimer = clearTimeout,
} = {}) {
  let timer = null;
  let active = false;
  let stopped = false;
  let inFlight = false;

  function schedule(delay) {
    if (stopped || !active) return;
    timer = setTimer(tick, delay);
  }

  async function tick() {
    timer = null;
    if (stopped || inFlight) return;
    inFlight = true;
    try {
      await run();
    } finally {
      inFlight = false;
      if (!stopped && active) schedule(intervalMs);
    }
  }

  return {
    start() {
      active = true;
      if (!stopped && timer === null && !inFlight) schedule(0);
    },
    pause() {
      active = false;
      if (timer !== null) {
        clearTimer(timer);
        timer = null;
      }
    },
    resume() {
      active = true;
      if (!stopped && timer === null && !inFlight) schedule(0);
    },
    stop() {
      stopped = true;
      active = false;
      if (timer !== null) {
        clearTimer(timer);
        timer = null;
      }
    },
    isRunning() {
      return inFlight;
    },
  };
}

export function createApi(token, fetchImpl = (...args) => fetch(...args)) {
  async function request(method, path, body) {
    const headers = authHeaders(token);
    let payload;
    if (body !== undefined) {
      headers['Content-Type'] = 'application/json';
      payload = JSON.stringify(body);
    }
    const response = await fetchImpl(path, {
      method,
      headers,
      body: payload,
      cache: 'no-store',
      credentials: 'same-origin',
    });
    let data = null;
    try {
      data = await response.json();
    } catch {
      data = null;
    }
    return { status: response.status, ok: response.ok, data };
  }

  return {
    job: () => request('GET', '/api/job'),
    status: () => request('GET', '/api/status'),
    jog: (move) => request('POST', '/api/jog', move),
    frame: () => request('POST', '/api/frame'),
    start: () => request('POST', '/api/start'),
    stop: () => request('POST', '/api/stop'),
  };
}

export function apiErrorMessage(result) {
  const message =
    result && result.data && result.data.error && result.data.error.message;
  return typeof message === 'string' && message
    ? message
    : 'MakerLaser could not complete that action.';
}

function memoryStorage() {
  const values = new Map();
  return {
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key),
  };
}

function sessionStorageOrMemory() {
  try {
    if (typeof window !== 'undefined' && window.sessionStorage) return window.sessionStorage;
  } catch {
    // Some private browsing modes throw on storage access.
  }
  return memoryStorage();
}

function formatMm(value) {
  return Number.isFinite(value) ? value.toFixed(1) : '—';
}

function main() {
  if (typeof document === 'undefined') return;
  const byId = (id) => document.getElementById(id);
  const remote = byId('remote') || document.querySelector('.remote');
  if (!remote) return;

  const storage = sessionStorageOrMemory();
  const fromHash = tokenFromHash(window.location.hash);
  let token = fromHash || loadToken(storage);
  let expired = false;
  let networkError = false;
  let working = false;
  let job = null;
  let status = null;
  let jogStep = JOG_STEPS[1];
  let pollCount = 0;
  let lastConnected = null;
  let lastJobRunning = null;
  let lastBusy = null;

  if (fromHash) {
    saveToken(storage, fromHash);
    const rest = hashWithoutToken(window.location.hash);
    try {
      window.history.replaceState(
        null,
        '',
        window.location.pathname + window.location.search + rest,
      );
    } catch {
      // The token is already out of the request line; keep going even if history is locked.
    }
  }

  const api = createApi(token);
  const startGate = createStartGate(() => runAction(() => api.start()));
  const stepButtons = [];

  function setText(id, text) {
    const element = byId(id);
    if (element) element.textContent = text;
  }

  function showError(message) {
    const element = byId('error');
    if (!element || expired) return;
    element.textContent = message;
    element.hidden = false;
  }

  function clearError() {
    const element = byId('error');
    if (!element) return;
    element.textContent = '';
    element.hidden = true;
  }

  function expire(message) {
    if (expired) return;
    expired = true;
    clearToken(storage);
    loop.stop();
    const element = byId('expired');
    if (element) {
      element.textContent = message;
      element.hidden = false;
    }
    clearError();
    renderConnection();
    applyControls();
  }

  function handleExpired(result) {
    if (result && result.status === 401) {
      expire(EXPIRED_MESSAGE);
      return true;
    }
    return false;
  }

  function renderConnection() {
    const element = byId('connection');
    if (!element) return;
    let label = 'Connecting…';
    let tone = 'warn';
    if (expired) {
      label = 'Expired';
      tone = 'danger';
    } else if (networkError) {
      label = 'Reconnecting…';
      tone = 'warn';
    } else if (status && status.connected) {
      label = 'Connected';
      tone = 'ok';
    } else if (status) {
      label = 'Disconnected';
      tone = 'danger';
    }
    element.textContent = label;
    element.className = `pill ${tone}`;
  }

  function renderJob() {
    const manifest = job && job.job;
    setText('job-name', manifest && manifest.name ? manifest.name : 'Prepared job');
    setText(
      'job-size',
      manifest
        ? `${formatMm(manifest.width_mm)} × ${formatMm(manifest.height_mm)} mm`
        : '',
    );
  }

  function renderStatus() {
    const machine = status && status.machine;
    let machineText = '—';
    if (machine) {
      machineText = String(machine.state || 'unknown').toUpperCase();
    } else if (status && !status.connected) {
      machineText = 'Disconnected';
    }
    setText('machine-state', machineText);

    const position = machine && machine.position;
    if (
      position &&
      Number.isFinite(position.x) &&
      Number.isFinite(position.y)
    ) {
      setText('position', `X ${position.x.toFixed(2)} · Y ${position.y.toFixed(2)}`);
    } else {
      setText('position', '—');
    }

    let jobText = '—';
    if (status) {
      if (status.job_running) jobText = 'Running';
      else if (status.busy) jobText = 'Busy';
      else jobText = 'Idle';
    }
    setText('job-state', jobText);
  }

  function applyControls() {
    const available = controlAvailability({
      expired,
      networkError,
      working,
      connected: Boolean(status && status.connected),
      busy: Boolean(status && status.busy),
      jobRunning: Boolean(status && status.job_running),
      canJog: Boolean(job && job.can_jog),
      canFrame: Boolean(job && job.can_frame),
      canStart: Boolean(job && job.can_start),
    });

    for (const [id, enabled] of [
      ['jog-up', available.jog],
      ['jog-down', available.jog],
      ['jog-left', available.jog],
      ['jog-right', available.jog],
      ['frame', available.frame],
      ['start', available.start],
    ]) {
      const button = byId(id);
      if (button) button.disabled = !enabled;
    }
    for (const button of stepButtons) button.disabled = !available.jog;

    const stop = byId('stop');
    if (stop) stop.disabled = !available.stop;
  }

  async function loadJob() {
    try {
      const result = await api.job();
      if (handleExpired(result)) return;
      if (result.ok && result.data) {
        job = result.data;
        renderJob();
      } else {
        showError(apiErrorMessage(result));
      }
    } catch {
      showError('Could not reach MakerLaser. Check the Wi-Fi connection.');
    }
    applyControls();
  }

  async function poll() {
    if (expired) return;
    try {
      const result = await api.status();
      if (handleExpired(result)) return;
      if (result.ok && result.data) {
        status = result.data;
        networkError = false;
        clearError();
      } else {
        networkError = true;
        showError(apiErrorMessage(result));
      }
    } catch {
      networkError = true;
      showError('Could not reach MakerLaser. Check the Wi-Fi connection.');
    }
    renderStatus();
    renderConnection();

    // The job's can_* flags depend on the machine and the desktop's user origin, so refresh them
    // periodically (and immediately after a connection or run-state change). Five status ticks
    // keeps this cheap while making buttons recover after the desktop reconnects.
    if (status && !expired) {
      pollCount += 1;
      const changed =
        lastConnected !== null &&
        (lastConnected !== status.connected ||
          lastJobRunning !== status.job_running ||
          lastBusy !== status.busy);
      lastConnected = status.connected;
      lastJobRunning = status.job_running;
      lastBusy = status.busy;
      if (changed || pollCount % 5 === 0) await loadJob();
    }
    applyControls();
  }

  async function refreshState() {
    await loadJob();
    applyControls();
  }

  // STOP deliberately bypasses the `working` lock: it must still reach the machine while a jog,
  // frame or start request is outstanding. Pressing it repeatedly is safe; Stop is idempotent.
  async function stopNow() {
    if (expired) return;
    try {
      const result = await api.stop();
      if (handleExpired(result)) return;
      if (!result.ok) showError(apiErrorMessage(result));
      else clearError();
    } catch {
      showError('Could not reach MakerLaser. Check the Wi-Fi connection.');
    }
    await refreshState();
  }

  async function runAction(action) {
    if (expired || working) return;
    if (networkError) {
      showError('MakerLaser is not reachable. Check the Wi-Fi connection and try again.');
      return;
    }
    working = true;
    applyControls();
    try {
      const result = await action();
      if (handleExpired(result)) return;
      if (!result.ok) showError(apiErrorMessage(result));
      else clearError();
    } catch {
      showError('Could not reach MakerLaser. Check the Wi-Fi connection.');
    } finally {
      working = false;
      await refreshState();
    }
  }

  function wireJog(id, dx, dy) {
    const button = byId(id);
    if (!button) return;
    button.addEventListener('click', () => {
      const move = jogMove(jogStep, dx, dy);
      void runAction(() => api.jog(move));
    });
  }

  function buildStepButtons() {
    const container = byId('steps');
    if (!container) return;
    for (const value of JOG_STEPS) {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = `${value} mm`;
      button.className = value === jogStep ? 'on' : '';
      button.addEventListener('click', () => {
        jogStep = value;
        for (const other of stepButtons) other.className = other === button ? 'on' : '';
      });
      container.appendChild(button);
      stepButtons.push(button);
    }
  }

  buildStepButtons();
  wireJog('jog-up', 0, -1);
  wireJog('jog-down', 0, 1);
  wireJog('jog-left', -1, 0);
  wireJog('jog-right', 1, 0);

  const frameButton = byId('frame');
  if (frameButton) frameButton.addEventListener('click', () => void runAction(() => api.frame()));

  const startButton = byId('start');
  if (startButton) {
    startButton.addEventListener('click', () => {
      if (startButton.disabled) return;
      setText('confirm-job', job && job.job ? job.job.name : 'the prepared job');
      const backdrop = byId('confirm-backdrop');
      if (backdrop) backdrop.hidden = false;
      startGate.arm();
    });
  }

  const cancelButton = byId('confirm-cancel');
  if (cancelButton) {
    cancelButton.addEventListener('click', () => {
      startGate.cancel();
      const backdrop = byId('confirm-backdrop');
      if (backdrop) backdrop.hidden = true;
    });
  }

  const confirmButton = byId('confirm-start');
  if (confirmButton) {
    confirmButton.addEventListener('click', () => {
      const backdrop = byId('confirm-backdrop');
      if (backdrop) backdrop.hidden = true;
      void startGate.confirm();
    });
  }

  const stopButton = byId('stop');
  if (stopButton) stopButton.addEventListener('click', () => void stopNow());

  document.addEventListener('visibilitychange', () => {
    if (document.hidden) loop.pause();
    else loop.resume();
  });

  const loop = createPollLoop({ intervalMs: POLL_MS, run: poll });

  if (!token) {
    expire('No Send to Laser session. Scan the QR code in MakerLaser to connect this phone.');
    return;
  }

  renderConnection();
  applyControls();
  void loadJob();
  if (document.hidden) loop.pause();
  else loop.start();
}

if (typeof document !== 'undefined') main();
