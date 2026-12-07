import { useEffect, useState } from 'react';
import { CutPlannerOptions } from '@/components/CutPlannerOptions';
import { NumberField } from '@/components/NumberField';
import { MAX_TAB_SPACING_MM, MAX_TAB_WIDTH_MM, MIN_TAB_SPACING_MM, clampTabSpacing, clampTabWidth, tabSpacing, tabWidth } from '@/lib/cutTabs';
import { errorMessage } from '@/lib/format';
import { canMoveLayerTo, layerLockState, moveLayerTo, normalizeColor, setLayerLocked } from '@/lib/layerTools';
import {
  adoptAutomaticOrder,
  canMoveLayer,
  computeRunOrder,
  isCustomOrder,
  moveLayer,
  orderedLayers,
  runOrderWarning,
} from '@/lib/runOrder';
import { applyPresetToLayer, extrasFromLayer, findMatchingPreset, presetAppliedMessage, presetExtrasSuffix } from '@/lib/selectionInfo';
import { api } from '@/lib/tauri';
import { useNoticeStore } from '@/state/noticeStore';
import { useProjectStore } from '@/state/projectStore';
import type { DitherAlgorithm, Layer, RasterOperation, RasterPowerMode } from '@/types/domain';

const DITHERS: Array<[DitherAlgorithm, string]> = [
  ['floyd_steinberg', 'Floyd-Steinberg'],
  ['jarvis', 'Jarvis'],
  ['stucki', 'Stucki'],
  ['atkinson', 'Atkinson'],
  ['none', 'Threshold (no dither)'],
];

/** A live raster preview of the first image on the layer, using the layer's settings. */
function RasterPreview({ assetId, params }: { assetId: string; params: RasterOperation }) {
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const key = JSON.stringify(params);

  useEffect(() => {
    let cancelled = false;
    const timer = setTimeout(() => {
      api
        .rasterPreview(assetId, JSON.parse(key) as RasterOperation, 360)
        .then((u) => {
          if (!cancelled) {
            setUrl(u);
            setError(null);
          }
        })
        .catch((e) => {
          if (!cancelled) setError(errorMessage(e));
        });
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [assetId, key]);

  if (error) return <p className="hint">Preview unavailable: {error}</p>;
  if (!url) return <p className="hint">Rendering preview…</p>;
  return <img className="raster-preview" src={url} alt="Image engraving preview" />;
}

function LayerCard({
  layer,
  runPosition,
  custom,
  canMoveUp,
  canMoveDown,
  dragging,
  dropTarget,
  onDragStart,
  onDragMove,
  onDragEnd,
}: {
  layer: Layer;
  /** 1 = runs first; 0 = this layer will not run (disabled or empty). */
  runPosition: number;
  custom: boolean;
  canMoveUp: boolean;
  canMoveDown: boolean;
  /** This card is being dragged. */
  dragging: boolean;
  /** The dragged layer would land here if it were let go now. */
  dropTarget: boolean;
  onDragStart: (id: string) => void;
  onDragMove: (x: number, y: number) => void;
  onDragEnd: (drop: boolean) => void;
}) {
  const project = useProjectStore((s) => s.project);
  const mutate = useProjectStore((s) => s.mutate);
  const selected = useProjectStore((s) => s.selected);
  const pathSelection = useProjectStore((s) => s.pathSelection);
  const assignPathsToLayer = useProjectStore((s) => s.assignPathsToLayer);
  const [presetName, setPresetName] = useState('');
  const notify = useNoticeStore((s) => s.show);

  if (!project) return null;

  const patch = (key: string, fn: (l: Layer) => void) =>
    mutate((p) => {
      const l = p.layers.find((x) => x.id === layer.id);
      if (l) fn(l);
    }, `layer-${layer.id}-${key}`);
  const patchRaster = (key: keyof RasterOperation, value: RasterOperation[keyof RasterOperation]) =>
    patch(`raster-${key}`, (l) => {
      (l.raster as unknown as Record<string, unknown>)[key] = value;
    });

  const objects = project.objects.filter((o) => o.layer_id === layer.id);
  const presets = project.materials.presets.filter((p) => p.for_layer_kind === layer.kind);
  const airSupported = project.machine.air_assist_supported;
  // The preset whose settings this layer has right now. It changes the moment a value is edited.
  const activePreset = findMatchingPreset(layer, presets, airSupported);
  const firstImage = objects.find((o) => o.kind.type === 'image');
  const lockState = layerLockState(project.objects, layer.id);
  const assign = () => {
    // A path pick moves only those paths (splitting their object if needed); otherwise the
    // whole selected objects move.
    if (pathSelection.length > 0) {
      assignPathsToLayer(layer.id);
      return;
    }
    mutate((p) => {
      for (const o of p.objects) if (selected.includes(o.id)) o.layer_id = layer.id;
    });
  };

  return (
    <details
      className="layer"
      open={layer.enabled}
      data-layer-id={layer.id}
      style={
        dragging
          ? { opacity: 0.6 }
          : dropTarget
            ? { outline: '2px solid var(--accent)', outlineOffset: '-2px' }
            : undefined
      }
    >
      <summary>
        <input
          type="checkbox"
          checked={layer.enabled}
          title="Enable or disable this layer"
          onClick={(e) => e.stopPropagation()}
          onChange={(e) => patch('enabled', (l) => (l.enabled = e.target.checked))}
        />
        <button
          className="mini"
          title="Drag up or down to change this layer's place in the list"
          style={{ cursor: 'grab', touchAction: 'none' }}
          onPointerDown={(e) => {
            e.preventDefault();
            e.currentTarget.setPointerCapture(e.pointerId);
            onDragStart(layer.id);
          }}
          onPointerMove={(e) => {
            if (dragging) onDragMove(e.clientX, e.clientY);
          }}
          onPointerUp={() => onDragEnd(true)}
          onPointerCancel={() => onDragEnd(false)}
          onClick={(e) => e.preventDefault()}
        >
          &#8801;
        </button>
        <i style={{ background: layer.color }} />
        <b>{layer.name}</b>
        {runPosition > 0 && (
          <span title="The order this layer runs in: #1 runs first" style={{ color: 'var(--accent)', fontWeight: 600 }}>
            #{runPosition}
          </span>
        )}
        <span className="count">{objects.length}</span>
        <button
          className="mini"
          disabled={!canMoveUp}
          title={custom ? 'Run this layer earlier' : 'Run this layer before the previous layer of the same type'}
          onClick={(e) => {
            e.preventDefault();
            mutate((p) => {
              moveLayer(p.layers, layer.id, -1, !custom);
            });
          }}
        >
          &#9650;
        </button>
        <button
          className="mini"
          disabled={!canMoveDown}
          title={custom ? 'Run this layer later' : 'Run this layer after the next layer of the same type'}
          onClick={(e) => {
            e.preventDefault();
            mutate((p) => {
              moveLayer(p.layers, layer.id, 1, !custom);
            });
          }}
        >
          &#9660;
        </button>
        <button
          className="mini"
          disabled={selected.length === 0 && pathSelection.length === 0}
          title="Move the selected artwork (or picked paths) to this layer"
          onClick={(e) => {
            e.preventDefault();
            assign();
          }}
        >
          Assign
        </button>
      </summary>

      <div className="grid">
        <label>Speed</label>
        <NumberField value={layer.speed_mm_min} min={1} onCommit={(v) => patch('speed', (l) => (l.speed_mm_min = v))} />
        <span className="unit">mm/min</span>
        <label>Power</label>
        <NumberField value={layer.power_percent} min={0.1} max={100} onCommit={(v) => patch('power', (l) => (l.power_percent = v))} />
        <span className="unit">%</span>
        <label>Passes</label>
        <NumberField value={layer.passes} min={1} max={100} onCommit={(v) => patch('passes', (l) => (l.passes = Math.round(v)))} />
        <span className="unit" />
        <label>Air assist</label>
        <input type="checkbox" checked={layer.air_assist} disabled={!project.machine.air_assist_supported} onChange={(e) => patch('air', (l) => (l.air_assist = e.target.checked))} />
        <span className="unit">{project.machine.air_assist_supported ? '' : 'not on this machine'}</span>
        <label>Colour</label>
        <input
          type="color"
          value={normalizeColor(layer.color) ?? '#FFFFFF'}
          title="The colour of this layer in the list and in the Objects panel"
          onChange={(e) => {
            const colour = normalizeColor(e.target.value);
            if (colour) patch('color', (l) => (l.color = colour));
          }}
        />
        <span className="unit">{layer.color}</span>
        <label title="Ticks Locked for every piece of artwork that is on this layer now (the same Locked box each object has in Properties). Artwork added to the layer later is not locked.">Lock artwork</label>
        <input
          type="checkbox"
          checked={lockState === 'all'}
          disabled={lockState === 'empty'}
          ref={(el) => {
            if (el) el.indeterminate = lockState === 'some';
          }}
          onChange={(e) => {
            const lock = e.target.checked;
            mutate((p) => {
              setLayerLocked(p.objects, layer.id, lock);
            });
          }}
        />
        <span className="unit">{lockState === 'empty' ? 'no artwork on this layer' : lockState === 'some' ? 'some is locked' : ''}</span>

        {layer.kind === 'cut' && (
          <>
            <label>Kerf</label>
            <NumberField value={layer.kerf_mm} min={0} max={2} onCommit={(v) => patch('kerf', (l) => (l.kerf_mm = v))} />
            <span className="unit">mm (0 = off)</span>
            <label title="Leaves a small stretch of the cut line uncut, this wide, in every outline, so the part stays attached to the sheet until you break it free. Holes get none. 0 = off.">Tab width</label>
            <NumberField value={tabWidth(layer)} min={0} max={MAX_TAB_WIDTH_MM} onCommit={(v) => patch('tabw', (l) => (l.tab_width_mm = clampTabWidth(v)))} />
            <span className="unit">mm (0 = off)</span>
            <label title="About how far apart the tabs are, measured along the outline. Every outline gets at least two if they fit, and never more than a quarter of it is left uncut.">Tab spacing</label>
            <NumberField value={tabSpacing(layer)} min={MIN_TAB_SPACING_MM} max={MAX_TAB_SPACING_MM} onCommit={(v) => patch('tabs', (l) => (l.tab_spacing_mm = clampTabSpacing(v)))} />
            <span className="unit">mm apart</span>
          </>
        )}

        {layer.kind === 'score' && (
          <>
            <label title="The power rises over this distance at the start of each line and falls over it at the end. Needs GRBL laser mode ($32=1). Cut layers are never ramped.">Ramp</label>
            <NumberField value={layer.ramp_mm ?? 0} min={0} max={10} onCommit={(v) => patch('ramp', (l) => (l.ramp_mm = v))} />
            <span className="unit">mm (0 = off)</span>
          </>
        )}

        {layer.kind === 'fill' && (
          <>
            <label>Spacing</label>
            <NumberField value={layer.line_spacing_mm} min={0.01} onCommit={(v) => patch('spacing', (l) => (l.line_spacing_mm = v))} />
            <span className="unit">mm</span>
            <label>Angle</label>
            <NumberField value={layer.fill_angle_deg} onCommit={(v) => patch('angle', (l) => (l.fill_angle_deg = v))} />
            <span className="unit">°</span>
            <label>Cross-hatch</label>
            <input type="checkbox" checked={layer.cross_hatch} onChange={(e) => patch('hatch', (l) => (l.cross_hatch = e.target.checked))} />
            <span className="unit" />
            <label>Overscan</label>
            <NumberField value={layer.overscan_mm ?? 0} min={0} max={25} onCommit={(v) => patch('overscan-fill', (l) => (l.overscan_mm = v))} />
            <span className="unit">mm (0 = off)</span>
            <label title="After the fill, trace the edge of every closed shape once, for a crisp edge">Outline</label>
            <input type="checkbox" checked={layer.fill_outline ?? false} onChange={(e) => patch('outline', (l) => (l.fill_outline = e.target.checked))} />
            <span className="unit">trace the edge</span>
          </>
        )}

        {layer.kind === 'image' && (
          <>
            <label>Resolution</label>
            <NumberField value={layer.raster.dpi} min={25} max={2540} onCommit={(v) => patchRaster('dpi', Math.round(v))} />
            <span className="unit">DPI</span>
            <label>Output</label>
            <select value={layer.raster.power_mode ?? 'quantized'} onChange={(e) => patchRaster('power_mode', e.target.value as RasterPowerMode)}>
              <option value="dithered">Dithered (on/off)</option>
              <option value="grayscale">Grayscale power</option>
              <option value="quantized">Quantized power</option>
            </select>
            <span className="unit" />
            {(layer.raster.power_mode ?? 'quantized') === 'dithered' && (
              <>
                <label>Dither</label>
                <select value={layer.raster.dither} onChange={(e) => patchRaster('dither', e.target.value as DitherAlgorithm)}>
                  {DITHERS.map(([value, label]) => (
                    <option key={value} value={value}>{label}</option>
                  ))}
                </select>
                <span className="unit" />
              </>
            )}
            {(layer.raster.power_mode ?? 'quantized') !== 'dithered' && (
              <>
                <label title="The lowest power used for a visible tone, as a percentage of the layer Power above">Minimum power</label>
                <NumberField value={layer.raster.min_power_percent ?? 0} min={0} max={100} onCommit={(v) => patchRaster('min_power_percent', v)} />
                <span className="unit">% of maximum</span>
                <label title="Pixels at this grey level or lighter are left blank">White cutoff</label>
                <NumberField value={layer.raster.white_cutoff ?? 250} min={0} max={255} onCommit={(v) => patchRaster('white_cutoff', Math.round(v))} />
                <span className="unit">0 to 255</span>
              </>
            )}
            {(layer.raster.power_mode ?? 'quantized') === 'quantized' && (
              <>
                <label>Power levels</label>
                <select value={layer.raster.power_levels ?? 16} onChange={(e) => patchRaster('power_levels', Number(e.target.value))}>
                  {[2, 4, 8, 16, 32].map((n) => <option key={n} value={n}>{n}</option>)}
                </select>
                <span className="unit" />
              </>
            )}
            <label>Scan</label>
            <select value={layer.raster.direction} onChange={(e) => patchRaster('direction', e.target.value as RasterOperation['direction'])}>
              <option value="horizontal">Horizontal</option>
              <option value="vertical">Vertical</option>
            </select>
            <span className="unit" />
            <label>Bidirectional</label>
            <input type="checkbox" checked={layer.raster.bidirectional} onChange={(e) => patchRaster('bidirectional', e.target.checked)} />
            <span className="unit" />
            <label>Overscan</label>
            <NumberField value={layer.overscan_mm ?? 0} min={0} max={25} onCommit={(v) => patch('overscan-image', (l) => (l.overscan_mm = v))} />
            <span className="unit">mm (0 = off)</span>
            <label>Brightness</label>
            <NumberField value={layer.raster.brightness} min={-100} max={100} onCommit={(v) => patchRaster('brightness', v)} />
            <span className="unit" />
            <label>Contrast</label>
            <NumberField value={layer.raster.contrast} min={-100} max={100} onCommit={(v) => patchRaster('contrast', v)} />
            <span className="unit" />
            <label>Gamma</label>
            <NumberField value={layer.raster.gamma} min={0.1} max={5} onCommit={(v) => patchRaster('gamma', v)} />
            <span className="unit" />
            <label title="The grey level where a pixel turns white (not burned) or black (burned). 128 is the middle. With the dither set to Threshold this is a plain cut-off.">Threshold</label>
            <NumberField value={layer.raster.threshold ?? 128} min={0} max={255} onCommit={(v) => patchRaster('threshold', Math.round(v))} />
            <span className="unit">0 to 255</span>
            <label title="Brings out the edges after the other adjustments. The small preview is made at a lower resolution than the real engraving, so judge sharpening on a scrap test.">Sharpen</label>
            <NumberField value={layer.raster.sharpen ?? 0} min={0} max={100} onCommit={(v) => patchRaster('sharpen', v)} />
            <span className="unit">% (0 = off)</span>
            <label>Invert</label>
            <input type="checkbox" checked={layer.raster.invert} onChange={(e) => patchRaster('invert', e.target.checked)} />
            <span className="unit" />
          </>
        )}
      </div>

      {layer.kind === 'image' && firstImage && firstImage.kind.type === 'image' && (
        <RasterPreview assetId={firstImage.kind.asset_id} params={layer.raster} />
      )}

      <div className="preset-row">
        <select
          value={activePreset?.id ?? ''}
          onChange={(e) => {
            const preset = presets.find((p) => p.id === e.target.value);
            if (!preset) return;
            notify('info', presetAppliedMessage(preset, layer.name, airSupported));
            mutate((p) => {
              const l = p.layers.find((x) => x.id === layer.id);
              if (!l) return;
              applyPresetToLayer(preset, l, p.machine.air_assist_supported);
            });
          }}
        >
          <option value="">{activePreset ? 'Choose another preset\u2026' : presets.length > 0 ? 'Custom settings: choose a preset\u2026' : 'No presets for this layer type'}</option>
          {presets.map((p) => (
            <option key={p.id} value={p.id}>{p.name}</option>
          ))}
        </select>
      </div>
      <p className="hint" style={{ margin: '2px 0 4px', color: activePreset ? 'var(--ok)' : undefined }}>
        {activePreset ? `Preset in use: ${activePreset.name}${presetExtrasSuffix(activePreset)}` : 'Custom settings (no preset applied)'}
      </p>
      <div className="preset-row">
        <input
          placeholder="Save these settings as a preset…"
          value={presetName}
          onChange={(e) => setPresetName(e.target.value)}
        />
        <button
          disabled={presetName.trim() === ''}
          onClick={() => {
            const name = presetName.trim();
            mutate((p) => {
              const l = p.layers.find((x) => x.id === layer.id);
              if (!l) return;
              p.materials.presets.push({
                id: crypto.randomUUID(),
                name,
                for_layer_kind: l.kind,
                speed_mm_min: l.speed_mm_min,
                power_percent: l.power_percent,
                passes: l.passes,
                air_assist: l.air_assist,
                ...extrasFromLayer(l),
                thickness_mm: null,
                notes: null,
              });
            });
            setPresetName('');
          }}
        >
          Save
        </button>
      </div>
    </details>
  );
}

export function LayersPanel() {
  const project = useProjectStore((s) => s.project);
  const mutate = useProjectStore((s) => s.mutate);
  const notify = useNoticeStore((s) => s.show);
  // Dragging a layer by its handle: which layer, and which layer it is over right now.
  const [dragId, setDragId] = useState<string | null>(null);
  const [overId, setOverId] = useState<string | null>(null);
  if (!project) return null;

  const custom = isCustomOrder(project);
  const startDrag = (id: string) => {
    setDragId(id);
    setOverId(null);
  };
  const moveDrag = (x: number, y: number) => {
    const card = document.elementFromPoint(x, y)?.closest('[data-layer-id]');
    setOverId(card instanceof HTMLElement ? (card.dataset.layerId ?? null) : null);
  };
  const endDrag = (drop: boolean) => {
    const from = dragId;
    const to = overId;
    setDragId(null);
    setOverId(null);
    if (!drop || !from || !to || from === to) return;
    if (!canMoveLayerTo(project.layers, from, to, !custom)) {
      notify('info', 'In the automatic order only layers of the same type can swap places. Choose "my own" order to put a layer anywhere.');
      return;
    }
    mutate((p) => {
      moveLayerTo(p.layers, from, to, !custom);
    });
  };
  const runOrder = computeRunOrder(project);
  const listed = orderedLayers(project.layers);
  const warning = runOrderWarning(project);

  return (
    <section className="panel">
      <h3>Layers</h3>
      <div className="preset-row" style={{ margin: '0 0 4px' }}>
        <select
          value={custom ? 'custom' : 'auto'}
          title="Which layer the laser runs first"
          onChange={(e) => {
            const wantCustom = e.target.value === 'custom';
            mutate((p) => {
              // Switching to your own order keeps today's order until you move a layer.
              if (wantCustom) adoptAutomaticOrder(p.layers);
              p.settings.custom_run_order = wantCustom;
            });
          }}
        >
          <option value="auto">Run order: engrave, score, then cut</option>
          <option value="custom">Run order: my own (top to bottom)</option>
        </select>
      </div>
      <p className="hint" style={{ margin: '2px 0 6px' }}>
        {custom
          ? 'Layers run from the top of this list to the bottom. Use the arrows to change it. #1 runs first.'
          : 'Engraving runs first and cutting last. The arrows reorder layers of the same type. Choose "my own" to put any layer first. #1 runs first.'}
      </p>
      {warning && <p className="banner danger">{warning}</p>}
      <CutPlannerOptions
        settings={project.settings}
        onChange={(key, value) =>
          mutate((p) => {
            p.settings[key] = value;
          })
        }
      />
      {listed.map((l) => (
        <LayerCard
          key={l.id}
          layer={l}
          runPosition={runOrder.indexOf(l.id) + 1}
          custom={custom}
          canMoveUp={canMoveLayer(project.layers, l.id, -1, !custom)}
          canMoveDown={canMoveLayer(project.layers, l.id, 1, !custom)}
          dragging={dragId === l.id}
          dropTarget={dragId !== null && overId === l.id && canMoveLayerTo(project.layers, dragId, l.id, !custom)}
          onDragStart={startDrag}
          onDragMove={moveDrag}
          onDragEnd={endDrag}
        />
      ))}
    </section>
  );
}
