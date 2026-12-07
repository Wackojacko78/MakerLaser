// Moving selected vector paths between operations (Cut / Score / Engrave) by moving them
// between layers. Pure TypeScript (no React, Konva or Tauri), unit-tested in plain Node
// (tests/pathReassign.test.ts).
//
// MakerLaser's operation settings live on layers, and an object belongs to one layer. A path
// selection can therefore be reassigned by splitting its object when only part of it moves:
// the selected paths become (or join) an object on the target layer. Geometry is copied
// unchanged, never rebuilt, and every target of one call changes in one project draft, so the
// store records one undo step.

import type { PathRef } from '@/lib/pathSelection';
import type {
  Layer,
  LayerKind,
  ProjectFile,
  RasterOperation,
  UUID,
  VectorObjectData,
  WorkspaceObject,
} from '@/types/domain';

/** What the user can reassign geometry to. Engrave is MakerLaser's Fill layer (vector fill). */
export type OperationTarget = 'cut' | 'score' | 'engrave';

/**
 * The display colour of each MakerLaser operation, the same as `LayerKind::default_color()`
 * in packages/common/src/layers.rs. These are the only colours an import is assigned by.
 */
export const OPERATION_COLOURS: Record<OperationTarget, string> = {
  cut: '#FF4D4D',
  score: '#4D8DFF',
  engrave: '#3DDC84',
};

/** The display colour of each layer kind (Image has no operation target of its own). */
export const LAYER_COLOURS: Record<LayerKind, string> = {
  cut: OPERATION_COLOURS.cut,
  score: OPERATION_COLOURS.score,
  fill: OPERATION_COLOURS.engrave,
  image: '#B26DFF',
};

/**
 * The one automatic SVG-colour-to-operation rule: an exact match (ignoring case) with a
 * canonical MakerLaser operation colour. Nothing is inferred from hue or from "nearest"
 * colour, so an unrelated colour is never silently turned into a Cut. Null means "no
 * trustworthy mapping": the caller keeps the documented default (Score, the non-destructive
 * layer).
 */
export function operationForSvgColour(colour: string | null | undefined): OperationTarget | null {
  if (!colour) return null;
  const wanted = colour.trim().toUpperCase();
  for (const target of ['cut', 'score', 'engrave'] as const) {
    if (OPERATION_COLOURS[target] === wanted) return target;
  }
  return null;
}

export function layerKindFor(target: OperationTarget): LayerKind {
  return target === 'engrave' ? 'fill' : target;
}

export function operationLabel(target: OperationTarget): string {
  switch (target) {
    case 'cut':
      return 'Cut';
    case 'score':
      return 'Score';
    case 'engrave':
      return 'Engrave';
  }
}

/** MakerLaser's default raster settings, the same as `RasterOperation::default()` in Rust. */
function defaultRaster(): RasterOperation {
  return {
    dpi: 254,
    power_mode: 'dithered',
    min_power_percent: 0,
    power_levels: 8,
    white_cutoff: 250,
    dither: 'floyd_steinberg',
    direction: 'horizontal',
    bidirectional: true,
    brightness: 0,
    contrast: 0,
    gamma: 1,
    invert: false,
    threshold: 128,
    sharpen: 0,
  };
}

/**
 * A new layer with MakerLaser's defaults, the same as `Layer::new` in
 * packages/common/src/layers.rs. Used only when a reassignment needs a layer type the project
 * does not have yet.
 */
export function newLayer(kind: LayerKind, name: string, zOrder: number): Layer {
  const [speed, power, air, passes] =
    kind === 'cut'
      ? [200, 100, true, 2]
      : kind === 'score'
        ? [1000, 15, false, 1]
        : [3000, 40, false, 1];
  const color = LAYER_COLOURS[kind];
  return {
    id: globalThis.crypto.randomUUID(),
    name,
    kind,
    speed_mm_min: speed,
    power_percent: power,
    passes,
    air_assist: air,
    enabled: true,
    z_order: zOrder,
    color,
    kerf_mm: 0,
    line_spacing_mm: 0.1,
    fill_angle_deg: 0,
    cross_hatch: false,
    raster: defaultRaster(),
    overscan_mm: 0,
    fill_outline: false,
    ramp_mm: 0,
    tab_width_mm: 0,
    tab_spacing_mm: 50,
  };
}

/** The first enabled layer of `kind`, else the first one, else a new layer added to the project. */
export function findOrCreateLayer(project: ProjectFile, kind: LayerKind): Layer {
  const existing =
    project.layers.find((l) => l.kind === kind && l.enabled) ?? project.layers.find((l) => l.kind === kind);
  if (existing) return existing;
  const zOrder = project.layers.reduce((max, l) => Math.max(max, l.z_order), -1) + 1;
  const name = kind === 'cut' ? 'Cut' : kind === 'score' ? 'Score' : kind === 'fill' ? 'Fill' : 'Image';
  const layer = newLayer(kind, name, zOrder);
  project.layers.push(layer);
  return layer;
}

/** The same paths/nodes/paint, only for `indices`, in that order. Other fields are shared. */
function subsetVectorData(data: VectorObjectData, indices: number[]): VectorObjectData {
  const pick = <T,>(list: T[] | undefined): T[] | undefined => {
    if (!list) return undefined;
    const out: T[] = [];
    for (const i of indices) {
      const item = list[i];
      if (item !== undefined) out.push(item);
    }
    return out;
  };
  const { path_paint, nodes, ...rest } = data;
  const out: VectorObjectData = { ...rest, paths: pick(data.paths) ?? [] };
  if (path_paint) out.path_paint = pick(path_paint);
  if (nodes) out.nodes = pick(nodes);
  return out;
}

/** True for plain vector artwork: an object whose paths can be split (not text or a shape, whose
 *  outlines are a recipe's result, and not an image). */
function isSplittable(
  object: WorkspaceObject,
): object is WorkspaceObject & { kind: VectorObjectData } {
  return object.kind.type === 'vector' && !object.kind.source;
}

export interface ReassignResult {
  /** Where the moved paths are now, in the same order they were moved. */
  moved: PathRef[];
  /** Paths that could not move (a missing object, a bad index, text or a shape). */
  skipped: number;
}

/**
 * Moves the paths named by `refs` to `targetLayerId`, changing `project` in place.
 *
 * * Every path of an object moves: the object itself changes layer (no split, same id).
 * * Some paths of an object move: a copy of the object holding exactly those paths is put
 *   right after it on the target layer, and they are taken out of the original. A vector
 *   object left with no outlines is removed. Layers are never deleted: an empty layer is the
 *   user's to keep, exactly as before.
 * * Text and shapes (objects with a `source`) are refused: their outlines are a recipe's
 *   result, so taking some of them away would leave the editor and the artwork disagreeing.
 */
export function reassignPaths(
  project: ProjectFile,
  refs: readonly PathRef[],
  targetLayerId: UUID,
): ReassignResult {
  const target = project.layers.find((l) => l.id === targetLayerId);
  if (!target || target.kind === 'image') return { moved: [], skipped: refs.length };

  const wanted = new Map<UUID, Set<number>>();
  for (const ref of refs) {
    const set = wanted.get(ref.objectId) ?? new Set<number>();
    set.add(ref.pathIndex);
    wanted.set(ref.objectId, set);
  }

  const moved: PathRef[] = [];
  // A copy of the list: new objects are inserted while it is walked.
  for (const object of [...project.objects]) {
    const indices = wanted.get(object.id);
    if (!indices) continue;
    if (!isSplittable(object)) continue;
    const pathCount = object.kind.paths.length;
    const valid = [...indices].filter((i) => Number.isInteger(i) && i >= 0 && i < pathCount);
    if (valid.length === 0) continue;

    // Already there: nothing to split or move, and the paths stay picked.
    if (object.layer_id === targetLayerId) {
      for (const pathIndex of valid) moved.push({ objectId: object.id, pathIndex });
      continue;
    }

    if (valid.length === pathCount) {
      object.layer_id = targetLayerId;
      for (const pathIndex of valid) moved.push({ objectId: object.id, pathIndex });
      continue;
    }

    const moving = new Set(valid);
    const keep: number[] = [];
    const take: number[] = [];
    for (let i = 0; i < pathCount; i++) (moving.has(i) ? take : keep).push(i);

    const original = object.kind;
    object.kind = subsetVectorData(original, keep);
    const copy: WorkspaceObject = {
      ...object,
      id: globalThis.crypto.randomUUID(),
      name: `${object.name} (${target.name})`,
      layer_id: targetLayerId,
      kind: subsetVectorData(original, take),
    };
    const at = project.objects.indexOf(object);
    project.objects.splice(at + 1, 0, copy);
    take.forEach((_, newIndex) => moved.push({ objectId: copy.id, pathIndex: newIndex }));
  }

  // An object left with no outlines has nothing to draw or run. (A split always leaves the
  // original with at least one path, so this only guards against malformed input.)
  project.objects = project.objects.filter(
    (o) => !(o.kind.type === 'vector' && o.kind.paths.length === 0),
  );
  // Every request that did not end up as a moved path: a missing object, a bad index, or an
  // object that cannot be split.
  return { moved, skipped: refs.length - moved.length };
}
