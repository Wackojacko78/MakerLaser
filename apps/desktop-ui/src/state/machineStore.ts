import { create } from 'zustand';
import type { GrblStatus, SerialPortInfo } from '@/types/domain';

interface MachineState {
  connected: boolean;
  reconnecting: boolean;
  simulated: boolean;
  port: string;
  baud: number;
  ports: SerialPortInfo[];
  useSimulator: boolean;
  status: GrblStatus | null;
  jogStep: number;

  setConnected: (connected: boolean, simulated: boolean) => void;
  setReconnecting: (reconnecting: boolean) => void;
  markConnectionLost: (autoReconnect: boolean) => void;
  setPort: (port: string) => void;
  setBaud: (baud: number) => void;
  setPorts: (ports: SerialPortInfo[]) => void;
  setUseSimulator: (use: boolean) => void;
  setStatus: (status: GrblStatus | null) => void;
  setJogStep: (mm: number) => void;
}

export const useMachineStore = create<MachineState>((set) => ({
  connected: false,
  reconnecting: false,
  simulated: false,
  port: '',
  baud: 115200,
  ports: [],
  useSimulator: true,
  status: null,
  jogStep: 10,

  setConnected: (connected, simulated) => set({ connected, simulated, reconnecting: false, status: null }),
  setReconnecting: (reconnecting) => set({ reconnecting }),
  markConnectionLost: (autoReconnect) =>
    set({ connected: false, reconnecting: autoReconnect, simulated: false, status: null }),
  setPort: (port) => set({ port }),
  setBaud: (baud) => set({ baud }),
  setPorts: (ports) =>
    set((s) => ({ ports, port: ports.some((p) => p.name === s.port) ? s.port : ports[0]?.name ?? '' })),
  setUseSimulator: (useSimulator) => set({ useSimulator }),
  setStatus: (status) => set({ status }),
  setJogStep: (jogStep) => set({ jogStep }),
}));
