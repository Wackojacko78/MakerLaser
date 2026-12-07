import { useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  applyDiscoverySelection,
  canDiscover,
  discoveryAlternativesText,
  discoveryStatusText,
  discoveryTransportText,
} from '@/lib/laserDiscovery';
import { connectionOf } from '@/lib/connectionSettings';
import { useMachineStore } from '@/state/machineStore';
import { laserDiscovery, useLaserDiscovery } from '@/state/laserDiscoveryStore';
import { useNoticeStore } from '@/state/noticeStore';
import { useProjectStore } from '@/state/projectStore';
import type { DiscoveredLaser, DiscoveryProgress } from '@/types/domain';

/**
 * "Find lasers on network" plus the small result list. Selecting a result writes the normal
 * machine connection in the project store, exactly as typing the address would.
 */
export function LaserDiscoveryPanel({ compact = false }: { compact?: boolean }) {
  const discovery = useLaserDiscovery();
  const connected = useMachineStore((s) => s.connected);
  const reconnecting = useMachineStore((s) => s.reconnecting);
  const mutate = useProjectStore((s) => s.mutate);
  const notify = useNoticeStore((s) => s.show);
  const allowed = canDiscover(connected, reconnecting);
  const busy = discovery.status === 'scanning' || discovery.status === 'cancelling';

  useEffect(() => {
    const unlisten = listen<DiscoveryProgress>('laser-discovery-progress', (event) => {
      laserDiscovery.progress(event.payload);
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  const choose = (laser: DiscoveredLaser) => {
    mutate((project) => {
      project.machine.connection = applyDiscoverySelection(
        connectionOf(project.machine),
        laser,
      );
    }, 'machine-connection-discovered');
    laserDiscovery.reset();
    notify('info', `Laser connection set to ${laser.host} (${discoveryTransportText(laser)}).`);
  };

  return (
    <div className={`laser-discovery${compact ? ' compact' : ''}`}>
      <div className="preset-row">
        <button
          disabled={!allowed || busy}
          onClick={() => void laserDiscovery.start()}
          title={
            allowed
              ? 'Search this computer’s private local network for FluidNC/GRBL lasers'
              : 'Disconnect from the laser before searching, so the search cannot compete with the active connection.'
          }
        >
          {busy ? 'Searching…' : 'Find lasers on network'}
        </button>
        {busy && (
          <button
            disabled={discovery.status === 'cancelling'}
            onClick={() => void laserDiscovery.cancel()}
            title="Stop searching. Probes already running finish within a second."
          >
            {discovery.status === 'cancelling' ? 'Stopping…' : 'Cancel'}
          </button>
        )}
      </div>

      <small className="hint" aria-live="polite">
        {allowed
          ? discoveryStatusText(discovery)
          : 'Disconnect from the laser before searching. Your saved address is unchanged.'}
      </small>

      {discovery.results.length > 0 && (
        <ul className="laser-results">
          {discovery.results.map((laser) => {
            const alternatives = discoveryAlternativesText(laser);
            return (
              <li key={`${laser.host}:${laser.protocol}:${laser.port}`} className="laser-result">
                <div>
                  <b>{laser.display_name}</b>
                  <span className="laser-host">{laser.host}</span>
                  <small>
                    {discoveryTransportText(laser)}
                    {laser.state ? ` · ${laser.state}` : ''}
                    {alternatives ? ` · ${alternatives}` : ''}
                  </small>
                </div>
                <button onClick={() => choose(laser)} title="Use this laser and save these connection settings">
                  Use this laser
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
