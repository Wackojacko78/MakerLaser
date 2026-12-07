import { create } from 'zustand';
import { api } from '@/lib/tauri';
import { rotateAbout, scaleAbout, translation, chain, worldBounds } from '@/lib/transform';
import { TEST_PREFIX, type TestGridResult } from '@/lib/testGrid';
import {
  connectedPaths,
  dominantColour,
  hitPath,
  samePath,
  uniquePaths,
  worldPaths,
  type PathRef,
} from '@/lib/pathSelection';
import {
  findOrCreateLayer,
  layerKindFor,
  operationForSvgColour,
  reassignPaths,
  type OperationTarget,
} from '@/lib/pathReassign';
import type { Point2, ProjectFile, Transform2D, UUID, WorkspaceObject } from '@/types/domain';

const HISTORY_LIMIT = 100;
const COALESCE_WINDOW_MS = 1000;

/** Deep copy of plain JSON data (the whole project is JSON-serialisable by design). */
export const clone = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

/**
 * Copy used for every edit and every undo snapshot. Everything is deep-copied EXCEPT each
 * object's `kind` (its vector paths / image reference), which is shared between
 * snapshots. By convention `kind` payloads are immutable: the UI only ever changes an
 * object's transform, layer, name and flags. This keeps 100 undo steps of a 50,000-point
 * SVG from costing 100 copies of its geometry, and lets the canvas memoise by reference.
 */
export function cloneProject(p: ProjectFile): ProjectFile {
  const rest = clone({ ...p, objects: [] as WorkspaceObject[] });
  return { ...rest, objects: p.objects.map((o) => ({ ...o, transform: { ...o.transform } })) };
}

interface ProjectState {
  project: ProjectFile | null;
  selected: UUID[];
  /** Individual vector paths picked inside their objects (empty when whole objects are selected). */
  pathSelection: PathRef[];
  /** Path-selection mode is armed: a canvas click picks a path instead of an object. */
  pathMode: boolean;
  past: ProjectFile[];
  future: ProjectFile[];
  /** Incremented on every change; the toolpath preview is valid only for one revision. */
  revision: number;
  savedRevision: number;
  filePath: string | null;
  lastCoalesce: { key: string; at: number } | null;

  loadProject: (project: ProjectFile, filePath: string | null) => void;
  markSaved: (filePath: string | null) => void;
  mutate: (fn: (p: ProjectFile) => void, coalesceKey?: string) => void;
  select: (id: UUID, additive?: boolean) => void;
  setSelection: (ids: UUID[]) => void;
  clearSelection: () => void;
  /** Arms path-selection mode (a click on the canvas then picks a path). */
  enterPathMode: () => void;
  /** Leaves path-selection mode and clears the pick. */
  exitPathMode: () => void;
  /** Picks the path under a workspace point, if any; additive follows Shift/Ctrl. */
  pickPathAt: (point: Point2, toleranceMm: number, additive?: boolean) => PathRef | null;
  /** Picks one path of an object; additive toggles it in or out. */
  selectPath: (ref: PathRef, additive?: boolean) => void;
  setPathSelection: (refs: PathRef[]) => void;
  clearPathSelection: () => void;
  /** Adds every path geometrically connected to `ref` to the pick. */
  selectConnectedPaths: (ref: PathRef, additive?: boolean) => void;
  /** Moves the picked paths to the Cut, Score or Engrave operation (one undo step). */
  reassignSelectedPaths: (target: OperationTarget) => void;
  /** Moves the picked paths to an existing layer (one undo step). */
  assignPathsToLayer: (layerId: UUID) => void;
  addObject: (object: WorkspaceObject) => void;
  /** Adds several objects as ONE undo step (an SVG import can be several colour groups). */
  addObjects: (objects: WorkspaceObject[]) => void;
  transformMany: (updates: Record<UUID, Transform2D>) => void;
  nudgeSelected: (dx: number, dy: number) => void;
  scaleSelectedAbout: (sx: number, sy: number) => void;
  rotateSelected: (deg: number) => void;
  removeSelected: () => void;
  /** Adds a generated test grid (replacing any earlier one) as ONE undo step. */
  addTestGrid: (grid: Pick<TestGridResult, 'layers' | 'objects'>) => void;
  /** Removes the test grid layers and their squares. Returns how many layers were removed. */
  removeTestGrid: () => number;
  duplicateSelected: () => void;
  undo: () => void;
  redo: () => void;
  sync: () => Promise<void>;
  nextZIndex: () => number;
  isDirty: () => boolean;
}

/**
 * The objects that hold the selected paths, as a whole-object selection: the Transformer,
 * the Properties panel and layer assignment all keep working while paths are picked.
 */
function objectsOf(refs: readonly PathRef[]): UUID[] {
  return [...new Set(refs.map((r) => r.objectId))];
}

export const useProjectStore = create<ProjectState>((set, get) => ({
  project: null,
  selected: [],
  pathSelection: [],
  pathMode: false,
  past: [],
  future: [],
  revision: 0,
  savedRevision: 0,
  filePath: null,
  lastCoalesce: null,

  loadProject: (project, filePath) =>
    set((s) => {
      const revision = s.revision + 1;
      return {
        project,
        filePath,
        selected: [],
        pathSelection: [],
        pathMode: false,
        past: [],
        future: [],
        revision,
        savedRevision: revision,
        lastCoalesce: null,
      };
    }),

  markSaved: (filePath) => set((s) => ({ savedRevision: s.revision, filePath })),

  mutate: (fn, coalesceKey) =>
    set((s) => {
      if (!s.project) return s;
      const next = cloneProject(s.project);
      fn(next);
      const now = Date.now();
      const coalesce =
        coalesceKey !== undefined &&
        s.lastCoalesce !== null &&
        s.lastCoalesce.key === coalesceKey &&
        now - s.lastCoalesce.at < COALESCE_WINDOW_MS;
      return {
        project: next,
        // A burst of edits to the same field (typing a number) is a single undo step.
        past: coalesce ? s.past : [...s.past.slice(-(HISTORY_LIMIT - 1)), s.project],
        future: [],
        revision: s.revision + 1,
        lastCoalesce: coalesceKey !== undefined ? { key: coalesceKey, at: now } : null,
      };
    }),

  select: (id, additive = false) =>
    set((s) => ({
      selected: additive
        ? s.selected.includes(id)
          ? s.selected.filter((x) => x !== id)
          : [...s.selected, id]
        : [id],
      pathSelection: [],
      pathMode: false,
    })),

  setSelection: (ids) => set({ selected: ids, pathSelection: [], pathMode: false }),
  clearSelection: () => set({ selected: [], pathSelection: [], pathMode: false }),

  enterPathMode: () => set({ pathMode: true }),

  exitPathMode: () => set({ pathMode: false, pathSelection: [] }),

  pickPathAt: (point, toleranceMm, additive = false) => {
    const project = get().project;
    if (!project) return null;
    // Drawing order, so a click on overlapping lines picks the one on top.
    const ordered = project.objects
      .filter((o) => o.visible && !o.locked)
      .sort((a, b) => a.z_index - b.z_index);
    const hit = hitPath(worldPaths(ordered), point, toleranceMm);
    if (hit) {
      get().selectPath(hit, additive);
    } else if (!additive) {
      set({ pathSelection: [] });
    }
    return hit;
  },

  selectPath: (ref, additive = false) =>
    set((s) => {
      const exists = s.pathSelection.some((r) => samePath(r, ref));
      const pathSelection = additive
        ? exists
          ? s.pathSelection.filter((r) => !samePath(r, ref))
          : [...s.pathSelection, ref]
        : [ref];
      return { pathSelection, pathMode: true, selected: objectsOf(pathSelection) };
    }),

  setPathSelection: (refs) => {
    const pathSelection = uniquePaths(refs);
    set({ pathSelection, pathMode: true, selected: objectsOf(pathSelection) });
  },

  clearPathSelection: () => set({ pathSelection: [], pathMode: false }),

  selectConnectedPaths: (ref, additive = false) => {
    const { project, pathSelection } = get();
    if (!project) return;
    const connected = connectedPaths(worldPaths(project.objects), ref);
    get().setPathSelection(additive ? [...pathSelection, ...connected] : connected);
  },

  reassignSelectedPaths: (target) => {
    const refs = get().pathSelection;
    if (refs.length === 0) return;
    let moved: PathRef[] = [];
    get().mutate((p) => {
      const layer = findOrCreateLayer(p, layerKindFor(target));
      moved = reassignPaths(p, refs, layer.id).moved;
    });
    set({ pathSelection: moved, pathMode: true, selected: objectsOf(moved) });
  },

  assignPathsToLayer: (layerId) => {
    const refs = get().pathSelection;
    if (refs.length === 0) return;
    let moved: PathRef[] = [];
    get().mutate((p) => {
      moved = reassignPaths(p, refs, layerId).moved;
    });
    set({ pathSelection: moved, pathMode: true, selected: objectsOf(moved) });
  },

  addObject: (object) => get().addObjects([object]),

  addObjects: (objects) => {
    if (objects.length === 0) return;
    get().mutate((p) => {
      for (const object of objects) {
        const o: WorkspaceObject = { ...object, transform: { ...object.transform } };
        if (o.layer_id === null) {
          // SVG geometry whose colour is exactly a MakerLaser operation colour starts on
          // that operation. Anything else keeps the old, non-destructive Score default: an
          // arbitrary colour is never guessed into a Cut (see lib/pathReassign.ts).
          const target = o.kind.type === 'vector' ? operationForSvgColour(dominantColour(o)) : null;
          const wanted = o.kind.type === 'image' ? 'image' : target ? layerKindFor(target) : 'score';
          o.layer_id =
            p.layers.find((l) => l.kind === wanted)?.id ??
            p.layers.find((l) => l.kind === 'score')?.id ??
            null;
        }
        p.objects.push(o);
      }
    });
    set({ selected: objects.map((o) => o.id), pathSelection: [], pathMode: false });
  },

  transformMany: (updates) => {
    const ids = Object.keys(updates);
    if (ids.length === 0) return;
    get().mutate((p) => {
      for (const o of p.objects) {
        const t = updates[o.id];
        if (t) o.transform = t;
      }
    });
  },

  nudgeSelected: (dx, dy) => {
    const { project, selected } = get();
    if (!project || selected.length === 0) return;
    const updates: Record<UUID, Transform2D> = {};
    for (const o of project.objects) {
      if (selected.includes(o.id) && !o.locked) updates[o.id] = chain(o.transform, translation(dx, dy));
    }
    get().mutate((p) => {
      for (const o of p.objects) {
        if (updates[o.id]) o.transform = updates[o.id];
      }
    }, 'nudge');
  },

  scaleSelectedAbout: (sx, sy) => {
    const { project, selected } = get();
    if (!project || selected.length === 0) return;
    const boxes = project.objects.filter((o) => selected.includes(o.id)).map(worldBounds);
    let minX = Infinity;
    let minY = Infinity;
    for (const b of boxes) {
      if (b) {
        minX = Math.min(minX, b.minX);
        minY = Math.min(minY, b.minY);
      }
    }
    if (!Number.isFinite(minX)) return;
    get().mutate((p) => {
      for (const o of p.objects) {
        if (selected.includes(o.id) && !o.locked) o.transform = scaleAbout(o.transform, sx, sy, minX, minY);
      }
    }, 'resize');
  },

  rotateSelected: (deg) => {
    const { project, selected } = get();
    if (!project || selected.length === 0) return;
    const chosen = project.objects.filter((o) => selected.includes(o.id) && !o.locked);
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const o of chosen) {
      const b = worldBounds(o);
      if (b) {
        minX = Math.min(minX, b.minX);
        minY = Math.min(minY, b.minY);
        maxX = Math.max(maxX, b.maxX);
        maxY = Math.max(maxY, b.maxY);
      }
    }
    if (!Number.isFinite(minX)) return;
    const centre = { x: (minX + maxX) / 2, y: (minY + maxY) / 2 };
    get().mutate((p) => {
      for (const o of p.objects) {
        if (chosen.some((c) => c.id === o.id)) o.transform = rotateAbout(o.transform, deg, centre.x, centre.y);
      }
    });
  },

  removeSelected: () => {
    const ids = new Set(get().selected);
    if (ids.size === 0) return;
    get().mutate((p) => {
      p.objects = p.objects.filter((o) => !ids.has(o.id) || o.locked);
    });
    set({ selected: [], pathSelection: [], pathMode: false });
  },

  addTestGrid: (grid) => {
    get().mutate((p) => {
      const old = new Set(p.layers.filter((l) => l.name.startsWith(TEST_PREFIX)).map((l) => l.id));
      if (old.size > 0) {
        p.layers = p.layers.filter((l) => !old.has(l.id));
        p.objects = p.objects.filter((o) => o.layer_id === null || !old.has(o.layer_id));
      }
      p.layers.push(...grid.layers.map((l) => ({ ...l, raster: { ...l.raster } })));
      p.objects.push(...grid.objects.map((o) => ({ ...o, transform: { ...o.transform } })));
    });
    set({ selected: [], pathSelection: [], pathMode: false });
  },
  removeTestGrid: () => {
    const project = get().project;
    if (!project) return 0;
    const old = new Set(project.layers.filter((l) => l.name.startsWith(TEST_PREFIX)).map((l) => l.id));
    if (old.size === 0) return 0;
    get().mutate((p) => {
      p.layers = p.layers.filter((l) => !old.has(l.id));
      p.objects = p.objects.filter((o) => o.layer_id === null || !old.has(o.layer_id));
    });
    set({ selected: [], pathSelection: [], pathMode: false });
    return old.size;
  },
  duplicateSelected: () => {
    const ids = new Set(get().selected);
    if (ids.size === 0) return;
    const created: UUID[] = [];
    get().mutate((p) => {
      let z = p.objects.reduce((m, o) => Math.max(m, o.z_index), -1);
      for (const o of p.objects.filter((x) => ids.has(x.id))) {
        const copy: WorkspaceObject = { ...o, transform: { ...o.transform } };
        copy.id = crypto.randomUUID();
        copy.name = `${o.name} copy`;
        copy.transform = chain(o.transform, translation(5, 5));
        copy.locked = false;
        copy.z_index = ++z;
        p.objects.push(copy);
        created.push(copy.id);
      }
    });
    set({ selected: created, pathSelection: [], pathMode: false });
  },

  undo: () =>
    set((s) => {
      const previous = s.past[s.past.length - 1];
      if (!previous || !s.project) return s;
      return {
        project: previous,
        past: s.past.slice(0, -1),
        future: [s.project, ...s.future],
        selected: [],
        pathSelection: [],
        pathMode: false,
        revision: s.revision + 1,
        lastCoalesce: null,
      };
    }),

  redo: () =>
    set((s) => {
      const next = s.future[0];
      if (!next || !s.project) return s;
      return {
        project: next,
        past: [...s.past, s.project],
        future: s.future.slice(1),
        selected: [],
        pathSelection: [],
        pathMode: false,
        revision: s.revision + 1,
        lastCoalesce: null,
      };
    }),

  sync: async () => {
    const project = get().project;
    if (project) await api.syncProject(project);
  },

  nextZIndex: () => (get().project?.objects.reduce((m, o) => Math.max(m, o.z_index), -1) ?? -1) + 1,
  isDirty: () => get().revision !== get().savedRevision,
}));
