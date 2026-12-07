// Types for the embedded phone remote. The implementation is plain browser JavaScript so the
// same file can be served by Rust and imported by the Vitest tests.

export interface TokenStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

export interface ApiResult<T = unknown> {
  status: number;
  ok: boolean;
  data: T | null;
}

export interface RemoteApi {
  job(): Promise<ApiResult>;
  status(): Promise<ApiResult>;
  jog(move: { dx: number; dy: number; feed: number }): Promise<ApiResult>;
  frame(laser?: boolean): Promise<ApiResult>;
  start(): Promise<ApiResult>;
  stop(): Promise<ApiResult>;
  unlock(): Promise<ApiResult>;
}

export interface ControlAvailabilityInput {
  expired: boolean;
  networkError: boolean;
  working?: boolean;
  connected: boolean;
  busy: boolean;
  jobRunning: boolean;
  machineState?: string;
  canJog: boolean;
  canFrame: boolean;
  canStart: boolean;
}

export interface ControlState {
  jog: boolean;
  frame: boolean;
  start: boolean;
  unlock: boolean;
  stop: boolean;
}

export interface UnlockFeedback {
  tone: 'ok' | 'warn' | 'danger';
  message: string;
  diagnostic: string;
}

export interface StartGate {
  arm(): void;
  cancel(): void;
  confirm(): Promise<unknown>;
  isArmed(): boolean;
}

export interface PollLoop {
  start(): void;
  pause(): void;
  resume(): void;
  stop(): void;
  isRunning(): boolean;
}

export interface PollLoopOptions {
  intervalMs?: number;
  run: () => Promise<void>;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
}

export const EXPIRED_MESSAGE: string;
export const JOG_STEPS: readonly number[];
export const JOG_FEED: number;

export function tokenFromHash(hash: string): string;
export function hashWithoutToken(hash: string): string;
export function loadToken(storage: TokenStorage | null | undefined): string;
export function saveToken(storage: TokenStorage | null | undefined, token: string): void;
export function clearToken(storage: TokenStorage | null | undefined): void;
export function authHeaders(token: string): Record<string, string>;
export function jogMove(
  step: number,
  dx: number,
  dy: number,
): { dx: number; dy: number; feed: number };
export function controlAvailability(input: ControlAvailabilityInput): ControlState;
export function unlockFeedback(
  result: ApiResult | null | undefined,
): UnlockFeedback;
export function createStartGate(start: () => Promise<unknown>): StartGate;
export function createPollLoop(options: PollLoopOptions): PollLoop;
export function createApi(token: string, fetchImpl?: typeof fetch): RemoteApi;
export function apiErrorMessage(result: ApiResult | null | undefined): string;
