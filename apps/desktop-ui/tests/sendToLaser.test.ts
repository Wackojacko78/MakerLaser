import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from '@/lib/tauri';
import {
  buildPhoneUrl,
  canSendToLaser,
  prepareSendToLaser,
  selectDefaultAddress,
} from '@/lib/sendToLaser';
import { frameLaser } from '@/state/frameLaserStore';
import { useJobStore } from '@/state/jobStore';
import { useProjectStore } from '@/state/projectStore';
import type {
  GenerateResponse,
  LanAddress,
  PreparedJobManifest,
  ProjectFile,
  SendPairing,
} from '@/types/domain';

const manifest: PreparedJobManifest = {
  id: 'prepared-1',
  name: 'Desk sign',
  line_count: 7,
  width_mm: 30,
  height_mm: 40,
  bounds: { min: { x: 10, y: 20 }, max: { x: 40, y: 60 } },
  start_from: 'absolute',
  job_origin: 'center',
  created_at_unix_ms: 1,
};

const pairing: SendPairing = {
  token: 'fragment-token',
  port: 39271,
  addresses: [{ ip: '192.168.1.20', name: 'Wi-Fi' }],
};

function generated(overrides: Partial<GenerateResponse> = {}): GenerateResponse {
  return {
    gcode_preview: '',
    line_count: 7,
    segments: [[10, 20, 40, 20, 1]],
    preview_simplified: false,
    stats: { travel_mm: 0, cut_mm: 30, engrave_mm: 0 },
    safety: { errors: [], warnings: [] },
    warnings: [],
    estimated_seconds: 1,
    ...overrides,
  };
}

beforeEach(() => {
  useProjectStore.setState({ project: null, revision: 7 });
  useJobStore.setState({ result: null, resultRevision: null, busy: false, running: false });
  frameLaser.setPercent(1);
});

afterEach(() => {
  vi.restoreAllMocks();
  frameLaser.setPercent(1);
});

describe('Send to Laser desktop flow', () => {
  it('uses the Rust prepare_job command instead of building a job in the browser', async () => {
    useProjectStore.setState({ project: {} as ProjectFile });
    useJobStore.setState({ result: generated(), resultRevision: 7 });
    vi.spyOn(api, 'syncProject').mockResolvedValue(undefined);
    const prepare = vi.spyOn(api, 'prepareJob').mockResolvedValue(manifest);
    const pair = vi.spyOn(api, 'sendPairing').mockResolvedValue(pairing);
    const generate = vi.spyOn(api, 'generate');

    const result = await prepareSendToLaser();

    expect(result).toEqual({ manifest, pairing });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(prepare).toHaveBeenCalledWith(1);
    expect(pair).toHaveBeenCalledTimes(1);
    expect(generate).not.toHaveBeenCalled();
  });

  it('carries the desktop framing power to the phone session', async () => {
    frameLaser.setPercent(3.5);
    useProjectStore.setState({ project: {} as ProjectFile });
    useJobStore.setState({ result: generated(), resultRevision: 7 });
    vi.spyOn(api, 'syncProject').mockResolvedValue(undefined);
    const prepare = vi.spyOn(api, 'prepareJob').mockResolvedValue(manifest);
    vi.spyOn(api, 'sendPairing').mockResolvedValue(pairing);

    await prepareSendToLaser();

    expect(prepare).toHaveBeenCalledWith(3.5);
  });

  it('does not request pairing when preparation fails', async () => {
    useProjectStore.setState({ project: {} as ProjectFile });
    useJobStore.setState({ result: generated(), resultRevision: 7 });
    vi.spyOn(api, 'syncProject').mockResolvedValue(undefined);
    vi.spyOn(api, 'prepareJob').mockRejectedValue(new Error('Safety check failed: laser power'));
    const pair = vi.spyOn(api, 'sendPairing');

    await expect(prepareSendToLaser()).rejects.toThrow('Safety check failed');
    expect(pair).not.toHaveBeenCalled();
  });

  it('is not offered just because artwork exists', async () => {
    const prepare = vi.spyOn(api, 'prepareJob');

    await expect(prepareSendToLaser()).rejects.toThrow('Generate and preview');
    expect(prepare).not.toHaveBeenCalled();
  });

  it('refuses a stale or unsafe generated result', () => {
    expect(
      canSendToLaser({
        hasResult: true,
        fresh: false,
        safe: true,
        busy: false,
        running: false,
      }),
    ).toBe(false);
    expect(
      canSendToLaser({
        hasResult: true,
        fresh: true,
        safe: false,
        busy: false,
        running: false,
      }),
    ).toBe(false);
    expect(
      canSendToLaser({
        hasResult: false,
        fresh: false,
        safe: false,
        busy: false,
        running: false,
      }),
    ).toBe(false);
    expect(
      canSendToLaser({
        hasResult: true,
        fresh: true,
        safe: true,
        busy: false,
        running: false,
      }),
    ).toBe(true);
  });
});

describe('phone URL', () => {
  it('uses the selected LAN address, port 39271 and the fragment token', () => {
    const url = buildPhoneUrl('192.168.1.20', 39271, 'secret');

    expect(url).toBe('http://192.168.1.20:39271/#token=secret');
    expect(url).toContain('#token=');
    expect(url).not.toContain('?token=');
  });

  it('never puts localhost in a phone URL', () => {
    expect(() => buildPhoneUrl('127.0.0.1', 39271, 'secret')).toThrow(/LAN address/);
    expect(() => buildPhoneUrl('0.0.0.0', 39271, 'secret')).toThrow(/LAN address/);
  });

  it('auto-selects one candidate and asks the user when there are several', () => {
    const one: LanAddress[] = [{ ip: '10.0.0.5', name: 'Wi-Fi' }];
    const many: LanAddress[] = [
      { ip: '10.0.0.5', name: 'Wi-Fi' },
      { ip: '192.168.1.20', name: 'Ethernet' },
    ];

    expect(selectDefaultAddress(one)).toBe('10.0.0.5');
    expect(selectDefaultAddress(many)).toBeNull();
    expect(selectDefaultAddress([])).toBeNull();
  });
});
