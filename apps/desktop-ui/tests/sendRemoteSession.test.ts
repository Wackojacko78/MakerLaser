import { describe, expect, it, vi } from 'vitest';
import {
  EXPIRED_MESSAGE,
  JOG_FEED,
  JOG_STEPS,
  authHeaders,
  clearToken,
  controlAvailability,
  createApi,
  createPollLoop,
  createStartGate,
  hashWithoutToken,
  jogMove,
  loadToken,
  saveToken,
  tokenFromHash,
} from '../../rust-core/src/send_api/remote/remote.js';

function storage() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
    removeItem: (key: string) => values.delete(key),
  };
}

describe('phone remote token handling', () => {
  it('reads the token from the URL fragment', () => {
    expect(tokenFromHash('#token=secret-value')).toBe('secret-value');
    expect(tokenFromHash('#foo=1&token=secret-value')).toBe('secret-value');
    expect(tokenFromHash('')).toBe('');
    expect(tokenFromHash('#other=1')).toBe('');
  });

  it('removes the token from the visible URL hash but keeps other values', () => {
    expect(hashWithoutToken('#token=secret-value')).toBe('');
    expect(hashWithoutToken('#token=secret-value&job=1')).toBe('#job=1');
    expect(hashWithoutToken('')).toBe('');
  });

  it('stores the token only in the supplied (session) storage', () => {
    const session = storage();
    saveToken(session, 'secret-value');
    expect(loadToken(session)).toBe('secret-value');
    clearToken(session);
    expect(loadToken(session)).toBe('');
    expect(loadToken(null)).toBe('');
  });

  it('authenticates API requests with a bearer header', () => {
    expect(authHeaders('secret-value')).toEqual({ Authorization: 'Bearer secret-value' });
    expect(authHeaders('')).toEqual({});
  });

  it('has the exact expiry message', () => {
    expect(EXPIRED_MESSAGE).toBe(
      'This Send to Laser session has expired. Scan the new QR code in MakerLaser.',
    );
  });
});

describe('phone remote controls', () => {
  const idle = {
    expired: false,
    networkError: false,
    working: false,
    connected: true,
    busy: false,
    jobRunning: false,
    canJog: true,
    canFrame: true,
    canStart: true,
  };

  it('enables all controls only when the machine is idle and reachable', () => {
    expect(controlAvailability(idle)).toEqual({
      jog: true,
      frame: true,
      start: true,
      stop: true,
    });
  });

  it('disables jog, frame and start while a job is running but keeps Stop available', () => {
    expect(controlAvailability({ ...idle, jobRunning: true })).toEqual({
      jog: false,
      frame: false,
      start: false,
      stop: true,
    });
  });

  it('treats a network error as no permission for control operations', () => {
    expect(controlAvailability({ ...idle, networkError: true })).toEqual({
      jog: false,
      frame: false,
      start: false,
      stop: true,
    });
  });

  it('disables everything after the session expires', () => {
    expect(controlAvailability({ ...idle, expired: true })).toEqual({
      jog: false,
      frame: false,
      start: false,
      stop: false,
    });
  });

  it('keeps jog bounded to the fixed steps and feed', () => {
    expect(JOG_STEPS).toEqual([0.1, 1, 10, 50]);
    expect(JOG_FEED).toBe(2000);
    expect(jogMove(50, -1, 0)).toEqual({ dx: -50, dy: 0, feed: 2000 });
    expect(jogMove(0.1, 0, 1)).toEqual({ dx: 0, dy: 0.1, feed: 2000 });
  });

  it('requires an explicit Start confirmation', async () => {
    const start = vi.fn().mockResolvedValue('started');
    const gate = createStartGate(start);

    await expect(gate.confirm()).resolves.toBeNull();
    expect(start).not.toHaveBeenCalled();

    gate.arm();
    await expect(gate.confirm()).resolves.toBe('started');
    expect(start).toHaveBeenCalledTimes(1);

    await gate.confirm();
    expect(start).toHaveBeenCalledTimes(1);
  });
});

describe('phone remote API calls', () => {
  it('uses only the fixed Phase 2 endpoints and the exact jog body', async () => {
    const calls: { path: string; init: RequestInit }[] = [];
    const fakeFetch = (async (path: string, init: RequestInit) => {
      calls.push({ path, init });
      return {
        status: 200,
        ok: true,
        json: async () => ({ ok: true }),
      } as Response;
    }) as unknown as typeof fetch;
    const api = createApi('secret-value', fakeFetch);

    await api.frame();
    await api.start();
    await api.stop();
    await api.jog(jogMove(10, 1, -1));

    expect(calls.map((call) => call.path)).toEqual([
      '/api/frame',
      '/api/start',
      '/api/stop',
      '/api/jog',
    ]);
    for (const call of calls) {
      expect(call.init.method).toBe('POST');
      expect((call.init.headers as Record<string, string>).Authorization).toBe(
        'Bearer secret-value',
      );
    }
    expect(JSON.parse(String(calls[3].init.body))).toEqual({ dx: 10, dy: -10, feed: 2000 });
  });
});

describe('phone status polling', () => {
  it('never starts a second status request while one is outstanding', async () => {
    vi.useFakeTimers();
    try {
      let release: (() => void) | null = null;
      let requests = 0;
      const run = vi.fn(() => {
        requests += 1;
        if (requests === 1) {
          return new Promise<void>((resolve) => {
            release = resolve;
          });
        }
        return Promise.resolve();
      });
      const loop = createPollLoop({ intervalMs: 1000, run });

      loop.start();
      await vi.advanceTimersByTimeAsync(0);
      expect(run).toHaveBeenCalledTimes(1);

      await vi.advanceTimersByTimeAsync(5000);
      expect(run).toHaveBeenCalledTimes(1);

      expect(release).not.toBeNull();
      release!();
      await vi.advanceTimersByTimeAsync(1000);
      expect(run).toHaveBeenCalledTimes(2);

      loop.stop();
      await vi.advanceTimersByTimeAsync(5000);
      expect(run).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
