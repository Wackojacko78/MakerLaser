// Path-level selection and geometric connectivity. Pure TypeScript (no React, Konva or Tauri),
// unit-tested in plain Node (tests/pathSelection.test.ts).
//
// An object can hold many vector paths (an imported SVG colour group, for example). Selecting
// one path of it is a selection of the path, not of the whole object, so a path is named by its
// object id and its index in that object's `paths` list.

import { PX_PER_MM } from '@/lib/constants';
import { applyToPoint } from '@/lib/transform';
import type { PathPaint, Point2, UUID, WorkspaceObject } from '@/types/domain';

export interface PathRef {
  objectId: UUID;
  pathIndex: number;
}

/**
 * How close two path ends must be to count as touching, in workspace millimetres. It is larger
 * than the 0.01 mm grid geometry is snapped to and the 0.02 mm curve flattening, so a shape whose
 * ends were rounded separately still connects, and smaller than any real gap in artwork.
 */
export const CONNECT_TOLERANCE_MM = 0.05;

export function pathKey(ref: PathRef): string {
  return `${ref.objectId}:${ref.pathIndex}`;
}

export function samePath(a: PathRef, b: PathRef): boolean {
  return a.objectId === b.objectId && a.pathIndex === b.pathIndex;
}

/** Removes repeats, keeping the first occurrence. */
export function uniquePaths(refs: readonly PathRef[]): PathRef[] {
  const seen = new Set<string>();
  const out: PathRef[] = [];
  for (const ref of refs) {
    const key = pathKey(ref);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(ref);
  }
  return out;
}

/** The colour a path is grouped under: its stroke, else its fill. Null when it has neither. */
export function groupColour(paint: PathPaint | undefined): string | null {
  return paint?.stroke ?? paint?.fill ?? null;
}

/** Every distinct colour of a vector object, in first-seen order (stroke before fill). */
export function objectColours(object: WorkspaceObject): string[] {
  if (object.kind.type !== 'vector') return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const paint of object.kind.path_paint ?? []) {
    for (const colour of [paint.stroke, paint.fill]) {
      if (colour && !seen.has(colour)) {
        seen.add(colour);
        out.push(colour);
      }
    }
  }
  return out;
}

/** The colour most of an object's paths share, for a swatch. Null without colour metadata. */
export function dominantColour(object: WorkspaceObject): string | null {
  if (object.kind.type !== 'vector') return null;
  const counts = new Map<string, number>();
  for (const paint of object.kind.path_paint ?? []) {
    const colour = groupColour(paint);
    if (colour) counts.set(colour, (counts.get(colour) ?? 0) + 1);
  }
  let best: string | null = null;
  let bestCount = -1;
  for (const [colour, count] of counts) {
    if (count > bestCount) {
      best = colour;
      bestCount = count;
    }
  }
  return best;
}

/** How many selected paths carry each colour, for the Properties panel. */
export function colourCounts(
  objects: readonly WorkspaceObject[],
  refs: readonly PathRef[],
): Array<{ colour: string | null; count: number }> {
  const byId = new Map(objects.map((o) => [o.id, o]));
  const counts = new Map<string, { colour: string | null; count: number }>();
  for (const ref of refs) {
    const object = byId.get(ref.objectId);
    if (!object || object.kind.type !== 'vector') continue;
    if (ref.pathIndex < 0 || ref.pathIndex >= object.kind.paths.length) continue;
    const colour = groupColour(object.kind.path_paint?.[ref.pathIndex]);
    const key = colour ?? '';
    const entry = counts.get(key) ?? { colour, count: 0 };
    entry.count++;
    counts.set(key, entry);
  }
  return [...counts.values()];
}

/** One path with its points already in workspace coordinates. */
export interface WorldPath {
  ref: PathRef;
  points: Point2[];
  closed: boolean;
  /** The source SVG gave this path a visible fill, so a click inside it counts too. */
  filled: boolean;
}

/** How far from a path a click still counts, in screen pixels (converted with the zoom). */
export const PATH_HIT_PX = 8;

/** The click tolerance in workspace mm at a view scale: a constant distance on screen. */
export function pathHitToleranceMm(viewScale: number): number {
  return PATH_HIT_PX / (PX_PER_MM * Math.max(viewScale, 1e-6));
}

/** Distance from `p` to the segment a-b. */
function segmentDistance(p: Point2, a: Point2, b: Point2): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const lengthSquared = dx * dx + dy * dy;
  let t = 0;
  if (lengthSquared > 0) {
    t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / lengthSquared;
    t = Math.max(0, Math.min(1, t));
  }
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

/** Even-odd inside test for a closed polygon. */
function pointInPolygon(p: Point2, points: readonly Point2[]): boolean {
  let inside = false;
  for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
    const a = points[i];
    const b = points[j];
    if (!a || !b) continue;
    if (a.y > p.y !== b.y > p.y && p.x < ((b.x - a.x) * (p.y - a.y)) / (b.y - a.y) + a.x) {
      inside = !inside;
    }
  }
  return inside;
}

/**
 * Distance from a point to a path's drawn lines (including the closing line of a closed one).
 * A closed path that the SVG filled also counts as 0 everywhere inside it, so clicking the
 * middle of a filled shape picks it just like clicking its edge.
 */
export function distanceToWorldPath(
  path: Pick<WorldPath, 'points' | 'closed' | 'filled'>,
  p: Point2,
): number {
  const points = path.points;
  const first = points[0];
  if (!first) return Infinity;
  if (points.length === 1) return Math.hypot(p.x - first.x, p.y - first.y);
  if (path.closed && path.filled && pointInPolygon(p, points)) return 0;
  let best = Infinity;
  for (let i = 0; i + 1 < points.length; i++) {
    const a = points[i];
    const b = points[i + 1];
    if (!a || !b) continue;
    best = Math.min(best, segmentDistance(p, a, b));
  }
  const last = points[points.length - 1];
  if (path.closed && last) best = Math.min(best, segmentDistance(p, last, first));
  return best;
}

/**
 * The path under a click, or null. `paths` is in drawing order (bottom to top): the nearest
 * path wins and an exact overlap picks the later, topmost one. `pickable` can rule paths out
 * (a locked object's paths are not picked).
 */
export function hitPath(
  paths: readonly WorldPath[],
  p: Point2,
  toleranceMm: number,
  pickable?: (ref: PathRef) => boolean,
): PathRef | null {
  if (!(toleranceMm >= 0)) return null;
  let best: PathRef | null = null;
  let bestDistance = toleranceMm;
  for (const path of paths) {
    if (pickable && !pickable(path.ref)) continue;
    const distance = distanceToWorldPath(path, p);
    // <= keeps the later path on a tie, which is the one drawn on top.
    if (distance <= bestDistance) {
      best = path.ref;
      bestDistance = distance;
    }
  }
  return best;
}

/** Every visible vector path of the objects, in workspace coordinates. */
export function worldPaths(objects: readonly WorkspaceObject[]): WorldPath[] {
  const out: WorldPath[] = [];
  for (const object of objects) {
    if (!object.visible || object.kind.type !== 'vector') continue;
    object.kind.paths.forEach((path, pathIndex) => {
      out.push({
        ref: { objectId: object.id, pathIndex },
        points: path.points.map((p) => applyToPoint(object.transform, p)),
        closed: path.closed,
        filled: object.kind.type === 'vector' && object.kind.path_paint?.[pathIndex]?.fill !== undefined,
      });
    });
  }
  return out;
}

/** The points of a path that can touch another path: both ends of an open line, every
 *  vertex of a closed outline (it has no ends). */
function connectionPoints(path: WorldPath): Point2[] {
  if (path.closed) return path.points;
  const first = path.points[0];
  const last = path.points[path.points.length - 1];
  if (!first) return [];
  if (!last || path.points.length === 1) return [first];
  return [first, last];
}

/**
 * The connected set that contains `start`: paths whose ends touch, directly or through other
 * paths. Only geometric endpoint distance counts, never colour. Built on demand with a grid
 * hash, so it is near-linear in the number of paths instead of comparing every pair.
 */
export function connectedPaths(
  paths: readonly WorldPath[],
  start: PathRef,
  tolerance = CONNECT_TOLERANCE_MM,
): PathRef[] {
  const startIndex = paths.findIndex((p) => samePath(p.ref, start));
  if (startIndex < 0) return [];
  const tol = Math.max(tolerance, 1e-9);
  const tol2 = tol * tol;
  const points = paths.map(connectionPoints);

  // One bucket per tolerance-sized cell; a point can only touch another in its own or an
  // adjacent cell, so each query checks nine buckets.
  const buckets = new Map<string, number[]>();
  const cellOf = (p: Point2) => `${Math.floor(p.x / tol)}:${Math.floor(p.y / tol)}`;
  points.forEach((list, index) => {
    for (const p of list) {
      const key = cellOf(p);
      const bucket = buckets.get(key);
      if (bucket) bucket.push(index);
      else buckets.set(key, [index]);
    }
  });

  const seen = new Set<number>([startIndex]);
  const queue = [startIndex];
  while (queue.length > 0) {
    const index = queue.pop();
    if (index === undefined) break;
    for (const p of points[index] ?? []) {
      const cx = Math.floor(p.x / tol);
      const cy = Math.floor(p.y / tol);
      for (let dx = -1; dx <= 1; dx++) {
        for (let dy = -1; dy <= 1; dy++) {
          for (const other of buckets.get(`${cx + dx}:${cy + dy}`) ?? []) {
            if (seen.has(other)) continue;
            const touches = (points[other] ?? []).some((q) => {
              const ddx = q.x - p.x;
              const ddy = q.y - p.y;
              return ddx * ddx + ddy * ddy <= tol2;
            });
            if (touches) {
              seen.add(other);
              queue.push(other);
            }
          }
        }
      }
    }
  }
  return paths.filter((_, index) => seen.has(index)).map((p) => p.ref);
}
