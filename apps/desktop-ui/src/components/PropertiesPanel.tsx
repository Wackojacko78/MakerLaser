import { NumberField } from '@/components/NumberField';
import { ObjectFields } from '@/components/ObjectFields';
import { NodesPanel } from '@/components/NodesPanel';
import { SelectionStats } from '@/components/SelectionStats';
import { colourCounts, objectColours } from '@/lib/pathSelection';
import { isAdditiveSelect } from '@/lib/selectionKeys';
import { boundsHeight, boundsWidth, unionBounds, worldBounds } from '@/lib/transform';
import { useProjectStore } from '@/state/projectStore';
import type { Bounds } from '@/lib/transform';

/** A small swatch of an SVG source colour (dashed when the artwork had none). */
function ColourSwatch({ colour }: { colour: string | null }) {
  return (
    <span
      title={colour ? `SVG colour ${colour}` : 'No SVG colour information'}
      style={{
        display: 'inline-block',
        width: 10,
        height: 10,
        borderRadius: 2,
        marginRight: 4,
        verticalAlign: 'middle',
        background: colour ?? 'transparent',
        border: colour ? '1px solid rgba(0,0,0,0.45)' : '1px dashed #6b7885',
      }}
    />
  );
}

export function PropertiesPanel() {
  const project = useProjectStore((s) => s.project);
  const selected = useProjectStore((s) => s.selected);
  const pathSelection = useProjectStore((s) => s.pathSelection);
  const pathMode = useProjectStore((s) => s.pathMode);
  const enterPathMode = useProjectStore((s) => s.enterPathMode);
  const mutate = useProjectStore((s) => s.mutate);
  const select = useProjectStore((s) => s.select);
  const nudge = useProjectStore((s) => s.nudgeSelected);
  const resize = useProjectStore((s) => s.scaleSelectedAbout);
  const rotate = useProjectStore((s) => s.rotateSelected);
  const clearPathSelection = useProjectStore((s) => s.clearPathSelection);
  const selectConnectedPaths = useProjectStore((s) => s.selectConnectedPaths);
  const reassignSelectedPaths = useProjectStore((s) => s.reassignSelectedPaths);
  const assignPathsToLayer = useProjectStore((s) => s.assignPathsToLayer);

  if (!project) return null;

  const chosen = project.objects.filter((o) => selected.includes(o.id));
  // One text or shape object selected: it can be opened and edited again.
  const only = chosen.length === 1 ? chosen[0] : undefined;
  const editSource = only && only.kind.type === 'vector' ? only.kind.source : undefined;
  let box: Bounds | null = null;
  for (const o of chosen) box = unionBounds(box, worldBounds(o));
  const sharedLayer = chosen.length > 0 && chosen.every((o) => o.layer_id === chosen[0].layer_id) ? chosen[0].layer_id : undefined;
  const sourceColours = [...new Set(chosen.flatMap((o) => objectColours(o)))];
  const pickedColours = colourCounts(project.objects, pathSelection);
  const firstPicked = pathSelection[0];

  const assignLayer = (layerId: string | null) => {
    if (pathSelection.length > 0 && layerId) {
      assignPathsToLayer(layerId);
      return;
    }
    mutate((p) => {
      for (const o of p.objects) if (selected.includes(o.id)) o.layer_id = layerId;
    });
  };

  const setFlag = (key: 'locked' | 'visible', value: boolean) =>
    mutate((p) => {
      for (const o of p.objects) if (selected.includes(o.id)) o[key] = value;
    });

  return (
    <section className="panel">
      <h3>Selection</h3>
      {pathMode && (
        <div className="field-row wide" style={{ marginBottom: 4 }}>
          <span className="hint" style={{ margin: 0, flex: 1 }}>
            {pathSelection.length > 0
              ? `Path selection: ${pathSelection.length} picked`
              : 'Path selection: click a path on the picture.'}
          </span>
          <button className="mini" onClick={clearPathSelection} title="Back to selecting whole objects (Esc)">
            Done
          </button>
        </div>
      )}
      {chosen.length === 0 || !box ? (
        <p className="hint">Select artwork to edit its position, size and layer.</p>
      ) : (
        <div className="props">
          {!pathMode && chosen.some((o) => o.kind.type === 'vector' && !o.locked) && (
            <div className="field-row wide">
              <button
                onClick={enterPathMode}
                title="Pick individual paths on the picture instead of whole objects. Click a path, Shift or Ctrl to add, then use Select connected or move it to Cut / Score / Engrave here."
              >
                Select paths
              </button>
            </div>
          )}
          <div className="field-row">
            <label>X</label>
            <NumberField value={box.minX} onCommit={(v) => nudge(v - box!.minX, 0)} />
            <label>Y</label>
            <NumberField value={box.minY} onCommit={(v) => nudge(0, v - box!.minY)} />
          </div>
          {editSource?.type !== 'shape' && (
            <div className="field-row">
              <label>W</label>
              <NumberField
                value={boundsWidth(box)}
                min={0.1}
                onCommit={(v) => boundsWidth(box!) > 1e-9 && resize(v / boundsWidth(box!), 1)}
              />
              <label>H</label>
              <NumberField
                value={boundsHeight(box)}
                min={0.1}
                onCommit={(v) => boundsHeight(box!) > 1e-9 && resize(1, v / boundsHeight(box!))}
              />
            </div>
          )}
          <SelectionStats objects={chosen} units={project.settings.units} />
          {sourceColours.length > 0 && (
            <div className="field-row wide">
              <label title="The colours this artwork had in the SVG it was imported from">SVG</label>
              <span>
                {sourceColours.map((colour) => (
                  <ColourSwatch key={colour} colour={colour} />
                ))}
              </span>
            </div>
          )}
          {pathSelection.length > 0 && (
            <div style={{ borderTop: '1px solid #2a3b4a', marginTop: 4, paddingTop: 4 }}>
              <div className="field-row wide">
                <label>Colour</label>
                <span>
                  {pickedColours.map(({ colour, count }) => (
                    <span key={colour ?? 'none'} style={{ marginRight: 8 }}>
                      <ColourSwatch colour={colour} />
                      {count}
                    </span>
                  ))}
                </span>
              </div>
              <div className="field-row wide">
                <label title="Move the picked paths to another operation. Cut, Score and Engrave are MakerLaser's Cut, Score and Fill layers.">
                  Move to
                </label>
                <button onClick={() => reassignSelectedPaths('cut')} title="Move the picked paths to the Cut layer">
                  Cut
                </button>
                <button onClick={() => reassignSelectedPaths('score')} title="Move the picked paths to the Score layer">
                  Score
                </button>
                <button onClick={() => reassignSelectedPaths('engrave')} title="Move the picked paths to the Fill layer (vector engraving)">
                  Engrave
                </button>
              </div>
              {firstPicked && (
                <div className="field-row wide">
                  <button
                    onClick={() => selectConnectedPaths(firstPicked, true)}
                    title="Add every path whose ends touch the picked one, directly or through other paths (0.05 mm tolerance). Colour does not matter."
                  >
                    Select connected
                  </button>
                </div>
              )}
            </div>
          )}
          {only && editSource && !only.locked && <ObjectFields id={only.id} variant="panel" />}
          {only && only.kind.type === 'vector' && <NodesPanel object={only} />}
          <div className="field-row wide">
            <button onClick={() => rotate(-90)} title="Rotate 90° anticlockwise">⟲ 90°</button>
            <button onClick={() => rotate(90)} title="Rotate 90° clockwise">⟳ 90°</button>
          </div>
          <div className="field-row wide">
            <label>Layer</label>
            <select
              value={sharedLayer ?? ''}
              onChange={(e) => assignLayer(e.target.value === '' ? null : e.target.value)}
            >
              {sharedLayer === undefined && <option value="">(mixed)</option>}
              <option value="">(none: will not run)</option>
              {project.layers.map((l) => (
                <option key={l.id} value={l.id}>{l.name}</option>
              ))}
            </select>
          </div>
          <div className="field-row wide">
            <label className="check">
              <input type="checkbox" checked={chosen.every((o) => o.locked)} onChange={(e) => setFlag('locked', e.target.checked)} />
              Locked
            </label>
          </div>
        </div>
      )}

      <h3>Objects</h3>
      <ul className="objects">
        {[...project.objects]
          .sort((a, b) => b.z_index - a.z_index)
          .map((o) => {
            const layer = project.layers.find((l) => l.id === o.layer_id);
            return (
              <li
                key={o.id}
                className={selected.includes(o.id) ? 'selected' : ''}
                onClick={(e) => select(o.id, isAdditiveSelect(e))}
              >
                <i style={{ background: layer?.color ?? '#6b7885' }} title={layer ? layer.name : 'No layer: will not run'} />
                {objectColours(o)
                  .slice(0, 3)
                  .map((colour) => (
                    <ColourSwatch key={colour} colour={colour} />
                  ))}
                <span className="name">{o.name}</span>
                <button
                  className="mini"
                  title={o.visible ? 'Hide' : 'Show'}
                  onClick={(e) => {
                    e.stopPropagation();
                    mutate((p) => {
                      const t = p.objects.find((x) => x.id === o.id);
                      if (t) t.visible = !t.visible;
                    });
                  }}
                >
                  {o.visible ? '👁' : '—'}
                </button>
                <button
                  className="mini"
                  title={o.locked ? 'Unlock' : 'Lock'}
                  onClick={(e) => {
                    e.stopPropagation();
                    mutate((p) => {
                      const t = p.objects.find((x) => x.id === o.id);
                      if (t) t.locked = !t.locked;
                    });
                  }}
                >
                  {o.locked ? '🔒' : '🔓'}
                </button>
              </li>
            );
          })}
        {project.objects.length === 0 && <li className="hint">Drop an SVG, DXF or image anywhere on the window.</li>}
      </ul>
    </section>
  );
}
