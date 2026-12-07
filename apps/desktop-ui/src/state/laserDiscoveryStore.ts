import { useSyncExternalStore } from 'react';
import { createLaserDiscoveryStore } from '@/lib/laserDiscovery';
import { api } from '@/lib/tauri';

/** The one explicit discovery scan. It is never started automatically. */
export const laserDiscovery = createLaserDiscoveryStore({
  run: () => api.findLasers(),
  cancel: () => api.cancelLaserDiscovery(),
});

export function useLaserDiscovery() {
  return useSyncExternalStore(laserDiscovery.subscribe, laserDiscovery.get);
}
