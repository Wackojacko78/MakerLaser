// UI state for explicit network discovery. Pure TypeScript (no React or Tauri imports), so it is
// unit-tested in plain Node. Rust does all subnet selection and probing; this file only remembers
// what the user started, shows progress, and turns a confirmed result into the existing connection
// settings when the user presses "Use this laser".

import type {
  ConnectionSettings,
  DiscoveredLaser,
  DiscoveryProgress,
  DiscoveryReport,
} from '@/types/domain';

export type DiscoveryStatus = 'idle' | 'scanning' | 'cancelling' | 'done' | 'error' | 'cancelled';

export interface LaserDiscoveryState {
  readonly status: DiscoveryStatus;
  readonly results: readonly DiscoveredLaser[];
  readonly scanned: number;
  readonly total: number;
  readonly error: string | null;
}

export interface LaserDiscoveryDeps {
  /** Starts the Rust scan. It resolves when the scan finishes or is cancelled. */
  run: () => Promise<DiscoveryReport>;
  /** Asks Rust to stop scheduling new probes. In-flight probes finish safely. */
  cancel: () => Promise<void>;
}

export interface LaserDiscoveryStore {
  get: () => LaserDiscoveryState;
  subscribe: (listener: () => void) => () => void;
  start: () => Promise<void>;
  cancel: () => Promise<void>;
  progress: (progress: DiscoveryProgress) => void;
  reset: () => void;
}

const IDLE: LaserDiscoveryState = {
  status: 'idle',
  results: [],
  scanned: 0,
  total: 0,
  error: null,
};

const messageOf = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);

/** Creates the small discovery store. Tests pass a fake `run`/`cancel`. */
export function createLaserDiscoveryStore(deps: LaserDiscoveryDeps): LaserDiscoveryStore {
  let state: LaserDiscoveryState = IDLE;
  let generation = 0;
  const listeners = new Set<() => void>();

  const set = (next: LaserDiscoveryState) => {
    state = next;
    listeners.forEach((listener) => listener());
  };

  const busy = () => state.status === 'scanning' || state.status === 'cancelling';

  return {
    get: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    start: async () => {
      if (busy()) return;
      const run = ++generation;
      set({ status: 'scanning', results: [], scanned: 0, total: 0, error: null });
      try {
        const report = await deps.run();
        if (run !== generation) return;
        set({
          status: report.cancelled ? 'cancelled' : 'done',
          results: report.lasers,
          scanned: report.scanned,
          total: report.total,
          error: null,
        });
      } catch (error) {
        if (run !== generation) return;
        set({
          status: 'error',
          results: [],
          scanned: 0,
          total: 0,
          error: messageOf(error),
        });
      }
    },
    cancel: async () => {
      if (state.status !== 'scanning') return;
      set({ ...state, status: 'cancelling' });
      try {
        await deps.cancel();
      } catch (error) {
        // The runner will settle the state when its current probe finishes. Do not discard the
        // results already shown, and never touch the saved connection here.
        set({ ...state, error: messageOf(error) });
      }
    },
    progress: (progress) => {
      if (!busy()) return;
      const total = Math.max(0, Math.round(progress.total));
      const scanned = Math.min(total, Math.max(0, Math.round(progress.done)));
      set({ ...state, scanned, total });
    },
    reset: () => {
      if (busy()) return;
      generation++;
      set(IDLE);
    },
  };
}

/** The button is unavailable while a connection is live, so probing cannot compete with it. */
export function canDiscover(connected: boolean, reconnecting: boolean): boolean {
  return !connected && !reconnecting;
}

/** The status line under the button. No-result and error text always keeps manual entry possible. */
export function discoveryStatusText(state: LaserDiscoveryState): string {
  switch (state.status) {
    case 'idle':
      return 'Find a FluidNC/GRBL laser on this computer’s local network.';
    case 'scanning':
      return state.total > 0
        ? `Searching ${state.scanned} of ${state.total} addresses…`
        : 'Searching your local network…';
    case 'cancelling':
      return 'Stopping the search…';
    case 'cancelled':
      return 'Search cancelled. Your saved connection was not changed.';
    case 'error':
      return `Search failed: ${state.error ?? 'unknown error'}. Your saved connection was not changed. You can still type the address above.`;
    case 'done':
      if (state.results.length > 0) {
        return `${state.results.length} laser${state.results.length === 1 ? '' : 's'} found.`;
      }
      return 'No laser found. Check that the laser is switched on and that this computer and the laser are on the same Wi-Fi or LAN. You can still type the address above.';
  }
}

export function discoveryTransportLabel(protocol: 'websocket' | 'telnet'): string {
  return protocol === 'websocket' ? 'WebSocket' : 'Telnet';
}

/** "WebSocket :80", the short line shown under each result. */
export function discoveryTransportText(laser: DiscoveredLaser): string {
  return `${discoveryTransportLabel(laser.protocol)} :${laser.port}`;
}

/** The other confirmed ways to reach the same host, for example "Telnet :23". */
export function discoveryAlternativesText(laser: DiscoveredLaser): string | null {
  const others = laser.transports
    .filter((transport) => transport.protocol !== laser.protocol || transport.port !== laser.port)
    .map((transport) => `${discoveryTransportLabel(transport.protocol)} :${transport.port}`);
  return others.length > 0 ? `Also: ${others.join(', ')}` : null;
}

/** The exact existing connection object the normal store expects. */
export function connectionFromLaser(laser: DiscoveredLaser): ConnectionSettings {
  return { kind: laser.protocol, host: laser.host.trim(), port: laser.port };
}

/**
 * Only an explicit "Use this laser" changes the connection. A null selection (no result, a
 * cancelled scan, an error) returns the existing settings untouched.
 */
export function applyDiscoverySelection(
  current: ConnectionSettings,
  laser: DiscoveredLaser | null,
): ConnectionSettings {
  return laser ? connectionFromLaser(laser) : current;
}
