import { beforeEach, describe, expect, it } from 'vitest';
import { useMachineStore } from '@/state/machineStore';
import type { GrblStatus } from '@/types/domain';

const store = () => useMachineStore.getState();
const staleStatus: GrblStatus = {
  state: 'idle',
  position: { x: 10, y: 20, z: 0 },
  is_machine_position: true,
  feed_rate_mm_min: 0,
  spindle_value: 0,
};

beforeEach(() => {
  useMachineStore.setState({ connected: false, reconnecting: false, simulated: false, status: null });
});

describe('machine connection recovery state', () => {
  it('clears stale status and starts reconnecting after a lost network link', () => {
    store().setConnected(true, false);
    store().setStatus(staleStatus);
    store().markConnectionLost(true);
    expect(store().connected).toBe(false);
    expect(store().reconnecting).toBe(true);
    expect(store().status).toBeNull();
  });

  it('stops without reconnecting when the lost link is serial', () => {
    store().setConnected(true, false);
    store().setStatus(staleStatus);
    store().markConnectionLost(false);
    expect(store().connected).toBe(false);
    expect(store().reconnecting).toBe(false);
    expect(store().status).toBeNull();
  });

  it('a successful reconnect clears the reconnecting state', () => {
    store().markConnectionLost(true);
    store().setConnected(true, false);
    expect(store().connected).toBe(true);
    expect(store().reconnecting).toBe(false);
    expect(store().status).toBeNull();
  });

  it('cancelling a reconnect leaves the machine disconnected', () => {
    store().markConnectionLost(true);
    store().setReconnecting(false);
    expect(store().connected).toBe(false);
    expect(store().reconnecting).toBe(false);
    expect(store().status).toBeNull();
  });

  it('a deliberate disconnect also stops reconnecting', () => {
    store().markConnectionLost(true);
    store().setConnected(false, false);
    expect(store().connected).toBe(false);
    expect(store().reconnecting).toBe(false);
  });
});
