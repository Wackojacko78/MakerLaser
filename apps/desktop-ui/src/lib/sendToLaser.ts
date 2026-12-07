// Desktop side of Send to Laser: eligibility, the Tauri pairing call and the phone URL.
//
// The job is always prepared by the existing Rust `prepare_job` command. Nothing here builds
// G-code or duplicates the Rust safety and fingerprint checks.

import { api } from '@/lib/tauri';
import { frameLaser } from '@/state/frameLaserStore';
import { useJobStore } from '@/state/jobStore';
import { useProjectStore } from '@/state/projectStore';
import type { LanAddress, PreparedJobManifest, SendPairing } from '@/types/domain';

export interface SendToLaserEligibility {
  hasResult: boolean;
  fresh: boolean;
  safe: boolean;
  busy: boolean;
  running: boolean;
}

export interface SendToLaserResult {
  manifest: PreparedJobManifest;
  pairing: SendPairing;
}

/** A job must have been generated from the current revision and pass the Rust safety report. */
export function canSendToLaser(input: SendToLaserEligibility): boolean {
  return input.hasResult && input.fresh && input.safe && !input.busy && !input.running;
}

/**
 * With one plausible LAN address the choice is obvious. With none, or more than one, the user
 * must choose: the dialog never silently guesses.
 */
export function selectDefaultAddress(addresses: readonly LanAddress[]): string | null {
  return addresses.length === 1 ? addresses[0].ip : null;
}

function isUsableLanIpv4(value: string): boolean {
  const parts = value.split('.');
  if (parts.length !== 4) return false;
  if (parts.some((part) => !/^\d{1,3}$/.test(part))) return false;
  const octets = parts.map((part) => Number(part));
  if (octets.some((octet) => octet < 0 || octet > 255)) return false;
  if (octets[0] === 0 || octets[0] === 127) return false;
  return true;
}

/** Builds the exact URL encoded in the QR code, with the token in the fragment. */
export function buildPhoneUrl(ip: string, port: number, token: string): string {
  const address = ip.trim();
  if (!isUsableLanIpv4(address)) {
    throw new Error('Choose a private LAN address for the phone.');
  }
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error('The Send to Laser port is not valid.');
  }
  if (!token) {
    throw new Error('The Send to Laser session is not ready.');
  }
  return `http://${address}:${port}/#token=${encodeURIComponent(token)}`;
}

/**
 * Runs the existing Rust preparation, then asks for the desktop-only pairing information.
 * If preparation fails, the error is thrown before any pairing information is requested, so
 * the caller never shows a QR code for a job that was not prepared.
 */
export async function prepareSendToLaser(): Promise<SendToLaserResult> {
  const project = useProjectStore.getState();
  const job = useJobStore.getState();
  const result = job.result;
  const eligible = canSendToLaser({
    hasResult: result !== null,
    fresh: result !== null && project.project !== null && job.resultRevision === project.revision,
    safe:
      result !== null &&
      result.safety.errors.length === 0 &&
      result.segments.length > 0,
    busy: job.busy,
    running: job.running,
  });
  if (!eligible) {
    throw new Error('Generate and preview a safe, current job before sending it to the laser.');
  }

  await project.sync();
  // The phone shows this power and Rust re-checks it, but the phone never sends a power value.
  const manifest = await api.prepareJob(frameLaser.get().percent);
  const pairing = await api.sendPairing();
  return { manifest, pairing };
}
