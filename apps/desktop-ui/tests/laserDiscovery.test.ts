import { describe, expect, it, vi } from 'vitest';
import {
  applyDiscoverySelection,
  canDiscover,
  connectionFromLaser,
  createLaserDiscoveryStore,
  discoveryAlternativesText,
  discoveryStatusText,
  discoveryTransportText,
} from '@/lib/laserDiscovery';
import type { ConnectionSettings, DiscoveredLaser, DiscoveryReport } from '@/types/domain';

const laser: DiscoveredLaser = {
  host: '192.168.1.39',
  display_name: 'FluidNC / GRBL',
  protocol: 'websocket',
  port: 80,
  state: 'idle',
  transports: [
    { protocol: 'websocket', port: 80 },
    { protocol: 'telnet', port: 23 },
  ],
};

const report = (overrides: Partial<DiscoveryReport> = {}): DiscoveryReport => ({
  lasers: [laser],
  scanned: 253,
  total: 253,
  cancelled: false,
  ...overrides,
});

const saved: ConnectionSettings = { kind: 'websocket', host: '192.168.1.250', port: 81 };

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('laser discovery store', () => {
  it('shows a scan, then the confirmed results', async () => {
    const run = deferred<DiscoveryReport>();
    const store = createLaserDiscoveryStore({ run: () => run.promise, cancel: async () => {} });

    const started = store.start();
    expect(store.get().status).toBe('scanning');
    expect(store.get().results).toEqual([]);

    run.resolve(report());
    await started;

    expect(store.get().status).toBe('done');
    expect(store.get().results).toEqual([laser]);
    expect(store.get().scanned).toBe(253);
    expect(store.get().total).toBe(253);
    expect(discoveryStatusText(store.get())).toBe('1 laser found.');
  });

  it('cancel asks Rust to stop, keeps the UI usable, and reports partial results', async () => {
    const run = deferred<DiscoveryReport>();
    const cancel = vi.fn(async () => {});
    const store = createLaserDiscoveryStore({ run: () => run.promise, cancel });

    const started = store.start();
    expect(store.get().status).toBe('scanning');

    const cancelling = store.cancel();
    expect(store.get().status).toBe('cancelling');
    expect(cancel).toHaveBeenCalledOnce();
    await cancelling;

    run.resolve(report({ lasers: [], scanned: 40, total: 253, cancelled: true }));
    await started;

    expect(store.get().status).toBe('cancelled');
    expect(store.get().scanned).toBe(40);
    expect(store.get().total).toBe(253);
    expect(discoveryStatusText(store.get())).toContain('saved connection was not changed');
  });

  it('a failed scan keeps manual entry available and never invents results', async () => {
    const store = createLaserDiscoveryStore({
      run: async () => {
        throw new Error('Could not inspect this computer’s network interfaces');
      },
      cancel: async () => {},
    });

    await store.start();

    expect(store.get().status).toBe('error');
    expect(store.get().results).toEqual([]);
    const text = discoveryStatusText(store.get());
    expect(text).toContain('Could not inspect');
    expect(text).toContain('still type the address above');
  });

  it('no results is a plain message, not an error, and keeps manual entry available', async () => {
    const store = createLaserDiscoveryStore({
      run: async () => report({ lasers: [], scanned: 253, total: 253 }),
      cancel: async () => {},
    });

    await store.start();

    expect(store.get().status).toBe('done');
    expect(discoveryStatusText(store.get())).toContain('No laser found');
    expect(discoveryStatusText(store.get())).toContain('still type the address above');
  });

  it('refuses a second scan while one is still running', async () => {
    const run = deferred<DiscoveryReport>();
    const store = createLaserDiscoveryStore({ run: () => run.promise, cancel: async () => {} });

    const started = store.start();
    await store.start();
    expect(store.get().status).toBe('scanning');

    run.resolve(report({ lasers: [] }));
    await started;
  });

  it('progress is clamped and ignored once the scan is no longer running', async () => {
    const run = deferred<DiscoveryReport>();
    const store = createLaserDiscoveryStore({ run: () => run.promise, cancel: async () => {} });
    const started = store.start();

    store.progress({ done: 10, total: 253 });
    expect(store.get().scanned).toBe(10);
    store.progress({ done: 300, total: 253 });
    expect(store.get().scanned).toBe(253);

    run.resolve(report({ lasers: [] }));
    await started;
    store.progress({ done: 1, total: 253 });
    expect(store.get().scanned).toBe(253);
  });

  it('reset clears a finished scan but does nothing while a scan is running', async () => {
    const run = deferred<DiscoveryReport>();
    const store = createLaserDiscoveryStore({ run: () => run.promise, cancel: async () => {} });

    const started = store.start();
    store.reset();
    expect(store.get().status).toBe('scanning');

    run.resolve(report());
    await started;
    expect(store.get().status).toBe('done');

    store.reset();
    expect(store.get().status).toBe('idle');
    expect(store.get().results).toEqual([]);
  });
});

describe('discovery UI helpers', () => {
  it('disables discovery while connected or reconnecting', () => {
    expect(canDiscover(false, false)).toBe(true);
    expect(canDiscover(true, false)).toBe(false);
    expect(canDiscover(false, true)).toBe(false);
  });

  it('describes the primary transport and any clean alternative', () => {
    expect(discoveryTransportText(laser)).toBe('WebSocket :80');
    expect(discoveryAlternativesText(laser)).toBe('Also: Telnet :23');
    expect(discoveryAlternativesText({ ...laser, transports: [laser.transports[0]] })).toBeNull();
  });

  it('turns a confirmed result into the normal connection settings (port 80)', () => {
    expect(connectionFromLaser(laser)).toEqual({ kind: 'websocket', host: '192.168.1.39', port: 80 });
  });

  it('a null selection never changes the saved connection', () => {
    expect(applyDiscoverySelection(saved, null)).toBe(saved);
    expect(applyDiscoverySelection(saved, laser)).toEqual({
      kind: 'websocket',
      host: '192.168.1.39',
      port: 80,
    });
  });
});
