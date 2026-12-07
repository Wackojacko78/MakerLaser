import { describe, expect, it } from 'vitest';
import {
  CONNECT_TOLERANCE_MM,
  colourCounts,
  connectedPaths,
  distanceToWorldPath,
  dominantColour,
  groupColour,
  hitPath,
  objectColours,
  pathHitToleranceMm,
  pathKey,
  uniquePaths,
  worldPaths,
  type PathRef,
} from '@/lib/pathSelection';
import type { Path2D, PathPaint, Transform2D, WorkspaceObject } from '@/types/domain';

const IDENTITY: Transform2D = { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 };

function vector(
  id: string,
  paths: Path2D[],
  options: { paint?: PathPaint[]; transform?: Transform2D; visible?: boolean } = {},
): WorkspaceObject {
  return {
    id,
    name: id,
    kind: {
      type: 'vector',
      paths,
      ...(options.paint ? { path_paint: options.paint } : {}),
    },
    transform: options.transform ?? { ...IDENTITY },
    layer_id: null,
    visible: options.visible ?? true,
    locked: false,
    z_index: 0,
  };
}

const seg = (x0: number, y0: number, x1: number, y1: number): Path2D => ({
  closed: false,
  points: [
    { x: x0, y: y0 },
    { x: x1, y: y1 },
  ],
});

const square = (x: number, y: number, s: number): Path2D => ({
  closed: true,
  points: [
    { x, y },
    { x: x + s, y },
    { x: x + s, y: y + s },
    { x, y: y + s },
  ],
});

const ref = (objectId: string, pathIndex: number): PathRef => ({ objectId, pathIndex });

describe('path identity', () => {
  it('names a path by its object and index', () => {
    expect(pathKey(ref('a', 2))).toBe('a:2');
    expect(pathKey(ref('a', 2))).not.toBe(pathKey(ref('a', 3)));
  });

  it('removes repeats and keeps the first order', () => {
    expect(uniquePaths([ref('b', 1), ref('a', 0), ref('b', 1)])).toEqual([ref('b', 1), ref('a', 0)]);
  });
});

describe('colour metadata', () => {
  it('groups by the stroke first, then the fill', () => {
    expect(groupColour({ stroke: '#FF0000', fill: '#00FF00' })).toBe('#FF0000');
    expect(groupColour({ fill: '#00FF00' })).toBe('#00FF00');
    expect(groupColour({})).toBeNull();
    expect(groupColour(undefined)).toBeNull();
  });

  it('lists the distinct colours of an object in order', () => {
    const o = vector('v', [], {
      paint: [
        { stroke: '#FF0000' },
        { fill: '#00FF00' },
        { stroke: '#FF0000', fill: '#00FF00' },
        {},
      ],
    });
    expect(objectColours(o)).toEqual(['#FF0000', '#00FF00']);
  });

  it('picks the colour most paths share for a swatch', () => {
    const o = vector('v', [], {
      paint: [{ stroke: '#FF0000' }, { fill: '#00FF00' }, { stroke: '#FF0000' }],
    });
    expect(dominantColour(o)).toBe('#FF0000');
    expect(dominantColour(vector('none', []))).toBeNull();
  });

  it('counts the colours of the picked paths only', () => {
    const objects = [
      vector('a', [seg(0, 0, 1, 0), seg(1, 0, 2, 0)], {
        paint: [{ stroke: '#FF0000' }, { fill: '#00FF00' }],
      }),
      vector('b', [seg(0, 1, 1, 1)], { paint: [{ stroke: '#FF0000' }] }),
    ];
    const counts = colourCounts(objects, [ref('a', 0), ref('a', 1), ref('b', 0), ref('a', 99)]);
    expect(counts).toEqual([
      { colour: '#FF0000', count: 2 },
      { colour: '#00FF00', count: 1 },
    ]);
  });
});

describe('world paths', () => {
  it('applies the object transform and skips hidden objects and images', () => {
    const moved = vector('m', [seg(0, 0, 2, 0)], { transform: { ...IDENTITY, e: 10, f: 5 } });
    const hidden = vector('h', [seg(0, 0, 1, 0)], { visible: false });
    const image: WorkspaceObject = {
      ...vector('i', []),
      kind: {
        type: 'image',
        asset_id: 'asset',
        format: 'png',
        source_path: null,
        width_px: 1,
        height_px: 1,
        dpi: 96,
      },
    };
    const paths = worldPaths([moved, hidden, image]);
    expect(paths).toHaveLength(1);
    expect(paths[0]?.points).toEqual([
      { x: 10, y: 5 },
      { x: 12, y: 5 },
    ]);
  });
});

describe('connected paths', () => {
  it('selects four touching segments that form a rectangle', () => {
    const paths = worldPaths([
      vector('r', [
        seg(0, 0, 10, 0),
        seg(10, 0, 10, 10),
        seg(10, 10, 0, 10),
        seg(0, 10, 0, 0),
      ]),
    ]);
    expect(connectedPaths(paths, ref('r', 0))).toEqual([
      ref('r', 0),
      ref('r', 1),
      ref('r', 2),
      ref('r', 3),
    ]);
  });

  it('follows a chain through other objects', () => {
    const paths = worldPaths([
      vector('a', [seg(0, 0, 5, 0)]),
      vector('b', [seg(5, 0, 5, 5)]),
      vector('c', [seg(5, 5, 0, 5)]),
    ]);
    expect(connectedPaths(paths, ref('b', 0))).toEqual([ref('a', 0), ref('b', 0), ref('c', 0)]);
  });

  it('does not connect separated geometry that shares a colour', () => {
    const red: PathPaint[] = [{ stroke: '#FF0000' }];
    const paths = worldPaths([
      vector('a', [seg(0, 0, 1, 0)], { paint: red }),
      vector('b', [seg(10, 0, 11, 0)], { paint: red }),
    ]);
    expect(connectedPaths(paths, ref('a', 0))).toEqual([ref('a', 0)]);
  });

  it('uses a small tolerance: 0.04 mm joins, 0.06 mm does not', () => {
    const near = worldPaths([vector('a', [seg(0, 0, 1, 0)]), vector('b', [seg(1.04, 0, 2, 0)])]);
    expect(connectedPaths(near, ref('a', 0))).toHaveLength(2);
    const far = worldPaths([vector('a', [seg(0, 0, 1, 0)]), vector('b', [seg(1.06, 0, 2, 0)])]);
    expect(connectedPaths(far, ref('a', 0))).toEqual([ref('a', 0)]);
    expect(CONNECT_TOLERANCE_MM).toBe(0.05);
  });

  it('connects a closed outline at any of its vertices', () => {
    const paths = worldPaths([
      vector('box', [square(0, 0, 10)]),
      vector('tail', [seg(10, 10, 20, 10)]),
    ]);
    expect(connectedPaths(paths, ref('tail', 0))).toEqual([ref('box', 0), ref('tail', 0)]);
  });

  it('a closed outline on its own is one connected set', () => {
    const paths = worldPaths([vector('box', [square(0, 0, 10), seg(50, 50, 60, 60)])]);
    expect(connectedPaths(paths, ref('box', 1))).toEqual([ref('box', 1)]);
  });

  it('an unknown starting path gives nothing', () => {
    expect(connectedPaths(worldPaths([vector('a', [seg(0, 0, 1, 0)])]), ref('nope', 0))).toEqual([]);
  });
});

describe('path hit testing', () => {
  it('picks the clicked segment of a rectangle made of four segments', () => {
    const paths = worldPaths([
      vector('r', [seg(0, 0, 10, 0), seg(10, 0, 10, 10), seg(10, 10, 0, 10), seg(0, 10, 0, 0)]),
    ]);
    expect(hitPath(paths, { x: 5, y: 0.2 }, 1)).toEqual(ref('r', 0));
    expect(hitPath(paths, { x: 10.2, y: 5 }, 1)).toEqual(ref('r', 1));
    expect(hitPath(paths, { x: 5, y: 20 }, 1)).toBeNull();
  });

  it('does not pick a disconnected segment of the same colour', () => {
    const red: PathPaint[] = [{ stroke: '#FF0000' }];
    const paths = worldPaths([
      vector('a', [seg(0, 0, 10, 0)], { paint: red }),
      vector('b', [seg(50, 0, 60, 0)], { paint: red }),
    ]);
    expect(hitPath(paths, { x: 55, y: 0.3 }, 1)).toEqual(ref('b', 0));
    expect(hitPath(paths, { x: 30, y: 0 }, 1)).toBeNull();
  });

  it('picks the nearest line, and the topmost of exactly overlapping ones', () => {
    const nearby = worldPaths([vector('a', [seg(0, 0, 10, 0)]), vector('b', [seg(0, 0.4, 10, 0.4)])]);
    expect(hitPath(nearby, { x: 5, y: 0.3 }, 1)).toEqual(ref('b', 0));
    const overlapping = worldPaths([vector('a', [seg(0, 0, 10, 0)]), vector('b', [seg(0, 0, 10, 0)])]);
    expect(hitPath(overlapping, { x: 5, y: 0.1 }, 1)).toEqual(ref('b', 0));
  });

  it('works on transformed imported objects', () => {
    const moved = vector('t', [seg(0, 0, 10, 0)], {
      transform: { a: 2, b: 0, c: 0, d: 2, e: 100, f: 50 },
    });
    const paths = worldPaths([moved]);
    expect(hitPath(paths, { x: 110, y: 50.2 }, 1)).toEqual(ref('t', 0));
    expect(hitPath(paths, { x: 5, y: 0 }, 1)).toBeNull();
  });

  it('gets easier to hit when zoomed out and tighter when zoomed in', () => {
    expect(pathHitToleranceMm(1)).toBeGreaterThan(pathHitToleranceMm(4));
    expect(pathHitToleranceMm(4)).toBeGreaterThan(pathHitToleranceMm(12));
    const paths = worldPaths([vector('a', [seg(0, 0, 10, 0)])]);
    const point = { x: 5, y: 1.5 };
    expect(hitPath(paths, point, pathHitToleranceMm(1))).toEqual(ref('a', 0));
    expect(hitPath(paths, point, pathHitToleranceMm(8))).toBeNull();
  });

  it('can rule out locked objects', () => {
    const paths = worldPaths([vector('locked', [seg(0, 0, 10, 0)]), vector('free', [seg(0, 1, 10, 1)])]);
    const unlocked = new Set(['free']);
    expect(hitPath(paths, { x: 5, y: 0.1 }, 1, (r) => unlocked.has(r.objectId))).toEqual(
      ref('free', 0),
    );
  });

  it('measures distance to the closing line of a closed outline too', () => {
    const path = worldPaths([vector('box', [square(0, 0, 10)])])[0];
    expect(path && distanceToWorldPath(path, { x: -0.2, y: 5 })).toBeCloseTo(0.2, 6);
  });

  it('clicks inside a filled closed shape, but not inside an unfilled one', () => {
    const filled = worldPaths([vector('f', [square(0, 0, 10)], { paint: [{ fill: '#FF0000' }] })]);
    expect(hitPath(filled, { x: 5, y: 5 }, 0.1)).toEqual(ref('f', 0));
    const stroked = worldPaths([vector('s', [square(0, 0, 10)], { paint: [{ stroke: '#FF0000' }] })]);
    expect(hitPath(stroked, { x: 5, y: 5 }, 0.1)).toBeNull();
    expect(hitPath(stroked, { x: 5, y: 0.05 }, 0.1)).toEqual(ref('s', 0));
  });
});
