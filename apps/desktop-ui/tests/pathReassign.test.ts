import { describe, expect, it } from 'vitest';
import {
  OPERATION_COLOURS,
  findOrCreateLayer,
  layerKindFor,
  newLayer,
  operationForSvgColour,
  operationLabel,
  reassignPaths,
} from '@/lib/pathReassign';
import type { Path2D, PathPaint, ProjectFile, VectorObjectData, WorkspaceObject } from '@/types/domain';

const path = (x: number): Path2D => ({
  closed: false,
  points: [
    { x, y: 0 },
    { x: x + 1, y: 0 },
  ],
});

function layer(kind: 'cut' | 'score' | 'fill' | 'image', name: string, id = `layer-${kind}`) {
  return {
    ...newLayer(kind, name, 0),
    id,
  };
}

function vector(id: string, count: number, extra: Partial<VectorObjectData> = {}): WorkspaceObject {
  const paths = Array.from({ length: count }, (_, i) => path(i));
  const paint: PathPaint[] = paths.map((_, i) => ({ stroke: ['#FF0000', '#00FF00', '#0000FF'][i % 3] }));
  return {
    id,
    name: id,
    kind: { type: 'vector', paths, path_paint: paint, ...extra },
    transform: { a: 1, b: 0, c: 0, d: 1, e: 3, f: 4 },
    layer_id: 'layer-score',
    visible: true,
    locked: false,
    z_index: 0,
  };
}

function project(objects: WorkspaceObject[], layers = [layer('cut', 'Cut'), layer('score', 'Score'), layer('fill', 'Fill'), layer('image', 'Image')]): ProjectFile {
  return {
    schema_version: 1,
    id: 'p',
    name: 'Test',
    machine: {
      id: 'm',
      name: 'M',
      controller: 'grbl1_1',
      bed_width_mm: 300,
      bed_height_mm: 300,
      origin: 'bottom_left',
      max_feed_rate_mm_min: 10000,
      max_spindle_value: 1000,
      homing_supported: false,
      air_assist_supported: true,
      baud_rate: 115200,
    },
    layers,
    objects,
    materials: { presets: [] },
    settings: { units: 'mm', grid_spacing_mm: 10, show_grid: true, show_origin: true },
  };
}

const vectorOf = (p: ProjectFile, id: string): VectorObjectData => {
  const object = p.objects.find((o) => o.id === id);
  if (!object || object.kind.type !== 'vector') throw new Error(`no vector ${id}`);
  return object.kind;
};

describe('operation targets', () => {
  it('maps Engrave to the Fill layer and keeps the others', () => {
    expect(layerKindFor('cut')).toBe('cut');
    expect(layerKindFor('score')).toBe('score');
    expect(layerKindFor('engrave')).toBe('fill');
    expect(operationLabel('engrave')).toBe('Engrave');
  });

  it('assigns only the exact canonical operation colours, never a near one', () => {
    expect(operationForSvgColour(OPERATION_COLOURS.cut)).toBe('cut');
    expect(operationForSvgColour(OPERATION_COLOURS.score)).toBe('score');
    expect(operationForSvgColour(OPERATION_COLOURS.engrave)).toBe('engrave');
    // The same colour in another case is still the same colour.
    expect(operationForSvgColour(OPERATION_COLOURS.cut.toLowerCase())).toBe('cut');
    // No trustworthy mapping: unrelated, and merely close, colours are not guessed.
    expect(operationForSvgColour('#FFFF00')).toBeNull();
    expect(operationForSvgColour('#FF0000')).toBeNull();
    expect(operationForSvgColour('#4D8DFE')).toBeNull();
    expect(operationForSvgColour(null)).toBeNull();
    expect(operationForSvgColour('')).toBeNull();
  });

  it('uses the canonical operation colours as the default layer colours', () => {
    expect(newLayer('cut', 'Cut', 0).color).toBe(OPERATION_COLOURS.cut);
    expect(newLayer('score', 'Score', 0).color).toBe(OPERATION_COLOURS.score);
    expect(newLayer('fill', 'Fill', 0).color).toBe(OPERATION_COLOURS.engrave);
  });
});

describe('reassignPaths', () => {
  it('splits a subset into a copy on the target layer and keeps the rest', () => {
    const p = project([vector('v', 3)]);
    const before = p.objects[0].kind;
    const result = reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }, { objectId: 'v', pathIndex: 2 }], 'layer-cut');
    expect(result.skipped).toBe(0);
    expect(p.objects).toHaveLength(2);
    const [rest, copy] = p.objects;
    expect(rest.id).toBe('v');
    expect(rest.layer_id).toBe('layer-score');
    expect(vectorOf(p, 'v').paths).toHaveLength(1);
    expect(copy.layer_id).toBe('layer-cut');
    expect(copy.transform).toEqual({ a: 1, b: 0, c: 0, d: 1, e: 3, f: 4 });
    const moved = vectorOf(p, copy.id);
    expect(moved.paths).toEqual([before.type === 'vector' ? before.paths[0] : undefined, before.type === 'vector' ? before.paths[2] : undefined]);
    expect(moved.path_paint).toEqual([{ stroke: '#FF0000' }, { stroke: '#0000FF' }]);
    expect(result.moved).toEqual([
      { objectId: copy.id, pathIndex: 0 },
      { objectId: copy.id, pathIndex: 1 },
    ]);
    // No geometry is lost or duplicated.
    expect(p.objects.reduce((n, o) => n + (o.kind.type === 'vector' ? o.kind.paths.length : 0), 0)).toBe(3);
  });

  it('keeps nodes and paint aligned with their paths', () => {
    const p = project([
      vector('v', 3, {
        nodes: [
          { closed: false, nodes: [{ x: 0, y: 0 }] },
          { closed: false, nodes: [{ x: 1, y: 0 }] },
          { closed: false, nodes: [{ x: 2, y: 0 }] },
        ],
      }),
    ]);
    reassignPaths(p, [{ objectId: 'v', pathIndex: 1 }], 'layer-cut');
    const copy = p.objects[1];
    expect(vectorOf(p, 'v').nodes).toEqual([{ closed: false, nodes: [{ x: 0, y: 0 }] }, { closed: false, nodes: [{ x: 2, y: 0 }] }]);
    expect(copy && vectorOf(p, copy.id).nodes).toEqual([{ closed: false, nodes: [{ x: 1, y: 0 }] }]);
    expect(copy && vectorOf(p, copy.id).path_paint).toEqual([{ stroke: '#00FF00' }]);
  });

  it('moves a whole object without splitting it', () => {
    const p = project([vector('v', 2)]);
    const result = reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }, { objectId: 'v', pathIndex: 1 }], 'layer-cut');
    expect(p.objects).toHaveLength(1);
    expect(p.objects[0].id).toBe('v');
    expect(p.objects[0].layer_id).toBe('layer-cut');
    expect(result.moved).toEqual([{ objectId: 'v', pathIndex: 0 }, { objectId: 'v', pathIndex: 1 }]);
  });

  it('does nothing when every path is already on the target layer', () => {
    const p = project([vector('v', 2)]);
    p.objects[0].layer_id = 'layer-cut';
    const before = JSON.parse(JSON.stringify(p));
    reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }], 'layer-cut');
    expect(p).toEqual(before);
  });

  it('moves an object whose every path moves instead of leaving an empty group behind', () => {
    const p = project([vector('v', 1), vector('w', 1)]);
    const result = reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }], 'layer-cut');
    expect(p.objects.map((o) => o.id)).toEqual(['v', 'w']);
    expect(p.objects.find((o) => o.id === 'v')?.layer_id).toBe('layer-cut');
    expect(p.objects.every((o) => o.kind.type !== 'vector' || o.kind.paths.length > 0)).toBe(true);
    expect(result.moved).toEqual([{ objectId: 'v', pathIndex: 0 }]);
  });

  it('refuses text and shapes, whose outlines are a recipe result', () => {
    const p = project([vector('t', 2, { source: { type: 'shape', shape: 'rectangle', width_mm: 1, height_mm: 1, corner_radius_mm: 0, sides: 4, inner_ratio: 0.5 } })]);
    const result = reassignPaths(p, [{ objectId: 't', pathIndex: 0 }], 'layer-cut');
    expect(result.skipped).toBe(1);
    expect(result.moved).toEqual([]);
    expect(p.objects).toHaveLength(1);
    expect(p.objects[0].layer_id).toBe('layer-score');
  });

  it('refuses an Image layer and a missing layer', () => {
    const p = project([vector('v', 1)]);
    expect(reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }], 'layer-image').skipped).toBe(1);
    expect(reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }], 'nope').skipped).toBe(1);
    expect(p.objects[0].layer_id).toBe('layer-score');
  });

  it('ignores bad indices and missing objects', () => {
    const p = project([vector('v', 2)]);
    const result = reassignPaths(
      p,
      [{ objectId: 'v', pathIndex: 5 }, { objectId: 'gone', pathIndex: 0 }, { objectId: 'v', pathIndex: -1 }],
      'layer-cut',
    );
    expect(result.moved).toEqual([]);
    expect(result.skipped).toBe(3);
    expect(vectorOf(p, 'v').paths).toHaveLength(2);
  });

  it('several targets in one draft leave every path exactly once', () => {
    const p = project([vector('v', 4)]);
    const first = reassignPaths(p, [{ objectId: 'v', pathIndex: 0 }, { objectId: 'v', pathIndex: 1 }], 'layer-cut');
    const second = reassignPaths(p, first.moved.map((r) => r), 'layer-fill');
    expect(second.moved.every((r) => r.objectId !== 'v')).toBe(true);
    const all = p.objects.flatMap((o) => (o.kind.type === 'vector' ? o.kind.paths : []));
    expect(all).toHaveLength(4);
    expect(new Set(all).size).toBe(4);
    const layers = p.objects.map((o) => `${o.layer_id}:${o.kind.type === 'vector' ? o.kind.paths.length : 0}`);
    expect(layers).toEqual(['layer-score:2', 'layer-fill:2']);
  });
});

describe('findOrCreateLayer', () => {
  it('reuses a layer of the kind, preferring an enabled one', () => {
    const disabled = { ...layer('cut', 'Cut old', 'cut-old'), enabled: false };
    const enabled = { ...layer('cut', 'Cut new', 'cut-new'), enabled: true };
    const p = project([], [disabled, enabled]);
    expect(findOrCreateLayer(p, 'cut').id).toBe('cut-new');
  });

  it('creates a layer with MakerLaser defaults when the project has none of that kind', () => {
    const p = project([], [layer('score', 'Score')]);
    const created = findOrCreateLayer(p, 'cut');
    expect(p.layers).toHaveLength(2);
    expect(created.kind).toBe('cut');
    expect(created.name).toBe('Cut');
    expect(created.z_order).toBe(1);
    expect(created.power_percent).toBe(100);
    expect(created.passes).toBe(2);
    expect(created.air_assist).toBe(true);
    expect(created.raster.dither).toBe('floyd_steinberg');
  });
});
