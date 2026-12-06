import { useState } from 'react';
import { machineSummary } from '@/lib/selectionInfo';
import {
  generateFlow,
  importFromDialog,
  newProjectFlow,
  openProjectFlow,
  saveFlow,
} from '@/lib/actions';
import { errorMessage } from '@/lib/format';
import { canSendToLaser, prepareSendToLaser, type SendToLaserResult } from '@/lib/sendToLaser';
import { useJobStore } from '@/state/jobStore';
import { useNoticeStore } from '@/state/noticeStore';
import { previewOptions, usePreviewOptions } from '@/state/previewStore';
import { useProjectStore } from '@/state/projectStore';
import { useRightTabStore } from '@/state/rightTabStore';
import { useViewStore } from '@/state/viewStore';
import { MachineSettingsDialog } from '@/components/MachineSettingsDialog';
import { SendToLaserDialog } from '@/components/SendToLaserDialog';
import { TestGridDialog } from '@/components/TestGridDialog';
import { ArrangeDialog } from '@/components/ArrangeDialog';

export function Toolbar() {
  const project = useProjectStore((s) => s.project);
  const dirty = useProjectStore((s) => s.revision !== s.savedRevision);
  const hasSelection = useProjectStore((s) => s.selected.length > 0);
  const canUndo = useProjectStore((s) => s.past.length > 0);
  const canRedo = useProjectStore((s) => s.future.length > 0);
  const mutate = useProjectStore((s) => s.mutate);
  const undo = useProjectStore((s) => s.undo);
  const redo = useProjectStore((s) => s.redo);
  const duplicate = useProjectStore((s) => s.duplicateSelected);
  const remove = useProjectStore((s) => s.removeSelected);
  const requestFit = useViewStore((s) => s.requestFit);
  const busy = useJobStore((s) => s.busy);
  const running = useJobStore((s) => s.running);
  const showPreview = useJobStore((s) => s.showPreview);
  const result = useJobStore((s) => s.result);
  const resultRevision = useJobStore((s) => s.resultRevision);
  const hasResult = result !== null;
  const revision = useProjectStore((s) => s.revision);
  const setShowPreview = useJobStore((s) => s.setShowPreview);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [gridOpen, setGridOpen] = useState(false);
  const [arrangeOpen, setArrangeOpen] = useState(false);
  const [sendPairing, setSendPairing] = useState<SendToLaserResult | null>(null);
  const rightTab = useRightTabStore((s) => s.tab);
  const toggleRightTab = useRightTabStore((s) => s.toggle);
  const shapeToolsOpen = rightTab === 'shape';
  const traceOpen = rightTab === 'trace';
  const travel = usePreviewOptions();

  if (!project) return null;

  const canSend = canSendToLaser({
    hasResult,
    fresh: result !== null && resultRevision === revision,
    safe:
      result !== null &&
      result.safety.errors.length === 0 &&
      result.segments.length > 0,
    busy,
    running,
  });

  const sendToLaser = async () => {
    try {
      setSendPairing(await prepareSendToLaser());
    } catch (error) {
      useNoticeStore.getState().show('error', `Send to Laser failed: ${errorMessage(error)}`);
    }
  };

  return (
    <header className="toolbar">
      <b className="brand">
        Maker<span>Laser</span>
      </b>
      <div className="group">
        <button onClick={() => void newProjectFlow()} title="New project (Ctrl+N)">New</button>
        <button onClick={() => void openProjectFlow()} title="Open project (Ctrl+O)">Open</button>
        <button onClick={() => void saveFlow(false)} title="Save (Ctrl+S)">Save</button>
        <button onClick={() => void saveFlow(true)} title="Save as (Ctrl+Shift+S)">Save as</button>
      </div>
      <div className="group">
        <button className="accent" onClick={() => void importFromDialog()} title="Import SVG, DXF or image (Ctrl+I)">
          Import
        </button>
      </div>
      <div className="group">
        <button onClick={undo} disabled={!canUndo} title="Undo (Ctrl+Z)">Undo</button>
        <button onClick={redo} disabled={!canRedo} title="Redo (Ctrl+Shift+Z)">Redo</button>
        <button onClick={duplicate} disabled={!hasSelection} title="Duplicate (Ctrl+D)">Duplicate</button>
        <button onClick={remove} disabled={!hasSelection} title="Delete (Del)">Delete</button>
      </div>
      <div className="group">
        <button onClick={requestFit} title="Fit the bed to the window">Fit</button>
        <button onClick={() => setArrangeOpen(true)} title="Align, space and repeat the selected objects">Arrange…</button>
        <button
          className={shapeToolsOpen ? 'accent' : undefined}
          aria-pressed={shapeToolsOpen}
          onClick={() => toggleRightTab('shape')}
          title="Combine, offset, round corners and repeat shapes. Opens the Shape tools tab in the right-hand panel."
        >
          Shape tools…
        </button>
        <button
          className={traceOpen ? 'accent' : undefined}
          aria-pressed={traceOpen}
          onClick={() => toggleRightTab('trace')}
          title="Turn the selected picture into outlines you can cut, score or fill. Opens the Trace tab in the right-hand panel."
        >
          Trace…
        </button>
        <button onClick={() => setGridOpen(true)} title="Add a speed x power material test grid">Test grid…</button>
        <button onClick={() => setSettingsOpen(true)} title="Machine, bed size and view settings">Machine…</button>
      </div>

      <span className="spacer" />
      <button
        onClick={() => setSettingsOpen(true)}
        title={`Machine: ${project.machine.name}\n${machineSummary(project.machine)}\nClick to change the machine`}
        style={{ maxWidth: 280, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', borderColor: 'var(--accent)' }}
      >
        Machine: <b>{project.machine.name}</b>
      </button>

      <input
        className="project-name"
        value={project.name}
        onChange={(e) =>
          mutate((p) => {
            p.name = e.target.value;
          }, 'project-name')
        }
        title="Project name"
      />
      <span className="dirty" title={dirty ? 'Unsaved changes' : 'All changes saved'}>{dirty ? '●' : ''}</span>

      <div className="group">
        <label className="check" title="Show the toolpath preview over the artwork">
          <input type="checkbox" checked={showPreview} disabled={!hasResult} onChange={(e) => setShowPreview(e.target.checked)} />
          Preview
        </label>
        <label
          className="check"
          title="Show the laser-off moves in the preview: travel between shapes and across gaps, and overscan run-ups. They are drawn faintly. Hiding them changes nothing about the job."
        >
          <input
            type="checkbox"
            checked={travel.showTravel}
            disabled={!hasResult || !showPreview}
            onChange={(e) => previewOptions.setShowTravel(e.target.checked)}
          />
          Travel
        </label>
        <button className="primary" onClick={() => void generateFlow()} disabled={busy || running} title="Generate toolpath and G-code (Ctrl+Enter)">
          {busy ? 'Generating…' : 'Generate & Preview'}
        </button>
        <button
          className="accent"
          onClick={() => void sendToLaser()}
          disabled={!canSend}
          title="Prepare this validated job and show a QR code for a phone on the same Wi-Fi"
        >
          Send to Laser…
        </button>
      </div>

      {settingsOpen && <MachineSettingsDialog onClose={() => setSettingsOpen(false)} />}
      {gridOpen && <TestGridDialog onClose={() => setGridOpen(false)} />}
      {arrangeOpen && <ArrangeDialog onClose={() => setArrangeOpen(false)} />}
      {sendPairing && (
        <SendToLaserDialog
          manifest={sendPairing.manifest}
          pairing={sendPairing.pairing}
          onClose={() => setSendPairing(null)}
        />
      )}
    </header>
  );
}
