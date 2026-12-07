import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  connectionOf,
  describeConnection,
  effectivePort,
  isNetwork,
} from '@/lib/connectionSettings';
import {
  applyDiscoverySelection,
  canDiscover,
  connectionFromLaser,
  createLaserDiscoveryStore,
  discoveryAlternativesText,
  discoveryStatusText,
  discoveryTransportText,
} from '@/lib/laserDiscovery';
import { useProjectStore } from '@/state/projectStore';
import type {
  ConnectionSettings,
  DiscoveredLaser,
  DiscoveryReport,
  MachineProfile,
  ProjectFile,
} from '@/types/domain';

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

  it('keeps a genuine Telnet endpoint as Telnet on port 23', () => {
    const telnet: DiscoveredLaser = {
      ...laser,
      protocol: 'telnet',
      port: 23,
      transports: [{ protocol: 'telnet', port: 23 }],
    };
    expect(discoveryTransportText(telnet)).toBe('Telnet :23');
    expect(discoveryAlternativesText(telnet)).toBeNull();
    expect(connectionFromLaser(telnet)).toEqual({
      kind: 'telnet',
      host: '192.168.1.39',
      port: 23,
    });
  });
});

const machineWith = (connection?: ConnectionSettings): MachineProfile =>
  ({
    id: 'machine-1',
    name: 'TwoTrees TTS-55 Pro',
    controller: 'grbl1_1',
    bed_width_mm: 300,
    bed_height_mm: 300,
    origin: 'bottom_left',
    max_feed_rate_mm_min: 3000,
    max_spindle_value: 1000,
    homing_supported: false,
    air_assist_supported: true,
    baud_rate: 115200,
    connection,
  }) as MachineProfile;

const projectWith = (connection?: ConnectionSettings): ProjectFile =>
  ({
    name: 'panel test',
    machine: machineWith(connection),
    objects: [],
    layers: [],
    settings: {},
  }) as unknown as ProjectFile;

// The repository's Vitest environment is plain Node with no DOM, so these assert the exact
// project-store state the Connection panel binds to (and the text it formats from it), rather
// than rendering React markup. The mutation below is the same one LaserDiscoveryPanel's
// "Use this laser" handler performs.
describe('connection panel after choosing a discovered laser', () => {
  beforeEach(() => {
    useProjectStore.setState({
      project: null,
      selected: [],
      past: [],
      future: [],
      revision: 0,
      savedRevision: 0,
      lastCoalesce: null,
    });
  });

  function choose(found: DiscoveredLaser) {
    useProjectStore.getState().mutate((project) => {
      project.machine.connection = applyDiscoverySelection(
        connectionOf(project.machine),
        found,
      );
    }, 'machine-connection-discovered');
    return useProjectStore.getState().project!;
  }

  it('switches to Wi-Fi (FluidNC) with the discovered host and port, not just a toast', () => {
    useProjectStore.setState({ project: projectWith(undefined) });
    const found: DiscoveredLaser = {
      ...laser,
      host: '192.168.178.39',
      port: 80,
      transports: [
        { protocol: 'websocket', port: 80 },
        { protocol: 'telnet', port: 23 },
      ],
    };

    const project = choose(found);
    const connection = connectionOf(project.machine);

    expect(connection).toEqual({
      kind: 'websocket',
      host: '192.168.178.39',
      port: 80,
    });
    expect(isNetwork(project.machine)).toBe(true);
    expect(effectivePort(connection)).toBe(80);
    // Exactly the line the Connection panel shows under the address.
    expect(describeConnection(connection)).toBe(
      'WebSocket (FluidNC) 192.168.178.39:80',
    );
  });

  it('shows the Telnet address and port for a genuine Telnet result', () => {
    useProjectStore.setState({ project: projectWith(undefined) });
    const found: DiscoveredLaser = {
      ...laser,
      host: '192.168.178.39',
      protocol: 'telnet',
      port: 23,
      transports: [{ protocol: 'telnet', port: 23 }],
    };

    const project = choose(found);
    const connection = connectionOf(project.machine);

    expect(connection).toEqual({
      kind: 'telnet',
      host: '192.168.178.39',
      port: 23,
    });
    expect(isNetwork(project.machine)).toBe(true);
    expect(describeConnection(connection)).toBe(
      'Telnet / raw TCP 192.168.178.39:23',
    );
  });
});
