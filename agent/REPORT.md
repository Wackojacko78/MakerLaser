# Implementation report: SVG colour import and path operation assignment

- **Task:** SVG colour import and path operation assignment
- **Reported:** 2026-12-07
- **Branch:** svg-colour-import
- **Base commit:** 1b38127
- **Outcome:** COMPLETE

## Task

Improve MakerLaser's SVG workflow so imported SVG colour information is preserved and useful for
laser operation assignment, and so the user can select individual vector paths or connected sets
of paths and reassign them between Cut, Score and Engrave inside MakerLaser, without editing the
SVG externally. The full specification is in agent/TASK.md.

## Outcome

COMPLETE. SVG stroke/fill colours are resolved, normalised and kept as optional per-path
metadata; each distinct colour is imported as its own object; individual and connected path
selection work on the canvas; picked paths can be moved between Cut, Score and Engrave through
the existing layer model, as one undoable step, and the result survives save/reopen. Automated
validation passes. No hardware test was required or performed, and none is claimed.

## Repository state before work

- Branch: `svg-colour-import`
- Commit: `1b38127` ("Merge pull request #6 from Wackojacko78/agent-workflow")
- Working tree: dirty before any edit, with the task cycle's own documents:
  modified `agent/HARDWARE_TEST.md`, `agent/HISTORY.md`, `agent/REPORT.md`, `agent/TASK.md`,
  `agent/VALIDATION.md`; untracked `agent/history/`. They were preserved, not discarded.

## Architecture findings

- The repository is a Rust workspace plus a React/TypeScript desktop UI. `packages/common`
  holds the serde domain models (`WorkspaceObject`, `VectorData`, `Layer`, `LaserOperation`),
  `packages/geometry` the SVG/DXF importers and Clipper2 geometry, `packages/project` the
  planner, toolpaths, G-code, safety and `.mlp` format, `packages/machine` the controller, and
  `apps/rust-core` the Tauri commands. The UI is React + Zustand + Konva.
- SVG import (`packages/geometry/src/svg_import.rs`) returned a flat `Vec<Path2D>` plus warnings;
  it ignored paint entirely and flattened every shape to its outline. `import_artwork`
  (`apps/rust-core/src/commands/import_cmds.rs`) made one `WorkspaceObject` from all of it, and
  the UI added that object to the project and put it on the default Score layer.
- Operations are derived from layers, not objects: `cam::plan_operations` groups objects by
  `layer_id` and `LayerKind` into `LaserOperation`s, then `toolpath::generate_toolpath` emits the
  moves. The UI never builds G-code. So per-path operation assignment belongs on the existing
  layer model, not in a second operation system.
- Selection was object-level (`selected: UUID[]`) in `projectStore`; the Konva Transformer, the
  Properties panel and the Layers panel all key off it. Undo stores whole-project snapshots that
  share each object's immutable `kind` payload.
- `.mlp` is a zip with `project.json`; every later field uses `#[serde(default)]`, so optional
  additions keep `schema_version` 1 and old projects load unchanged.

## Implementation

**Effective SVG colour.** New pure module `packages/geometry/src/svg_paint.rs` carries an
inherited `PaintStyle` (`fill`, `stroke`, `color`, `stroke-width`, `opacity`, `fill-opacity`,
`stroke-opacity`, `visibility`). The importer applies each element's presentation attributes and
then its `style` attribute (CSS order) on top of the parent's style, through groups, `use` and
`symbol` targets. `effective_paint()` returns a `PathPaint` only for paints that would be visible:
`none`/`transparent`, zero stroke width, zero opacity and `visibility:hidden` are dropped.

**Normalisation.** Colours are parsed to upper-case `#RRGGBB`: hex 3/4/6/8 digits (alpha 0 is
transparent), `rgb()`/`rgba()`, `hsl()`/`hsla()`, `currentColor` (against the inherited `color`),
`url(#id) fallback` (only the fallback colour; gradients are not rendered) and a table of common
CSS named colours. Equivalent spellings (`red`, `#f00`, `rgb(255,0,0)`) become one value, so they
cannot create duplicate groups. Unsupported named colours are honestly treated as no colour.

**Stroke and fill representation.** Geometry is still the outline, as before; there is no second
geometry for a fill. A path records its visible stroke and/or fill. When both are visible, both
are kept, and the grouping colour is the stroke (the outline is the stroke), else the fill.

**Imported grouping.** `SvgImportResult` now returns `path_paint` aligned with `paths`.
`import_artwork` shifts the whole artwork to the origin first (so groups stay aligned), then
splits paths by grouping colour, preserving first-appearance order: one `WorkspaceObject` per
colour, named `logo #FF0000` (or `logo (no colour)` when mixed), each carrying `path_paint`.
Single-colour and colourless SVGs still produce exactly one object named after the file, and
DXF/images are unchanged. The command now returns `{ objects, warnings }`; the UI adds all
objects in one undo step.

**Individual and multi-path selection.** Alt+click on a path picks it (Shift/Ctrl also held adds
it or takes it out, using the existing `isAdditiveSelect` convention); the object remains
selected so the rest of the UI keeps working, but the Transformer is hidden while paths are
picked. Picked paths are drawn cyan. This is documented in `docs/canvas-interactions.md`. A
locked object's paths cannot be picked.

**Connected selection.** The Properties panel's **Select connected** button expands a pick to
every path whose ends touch, directly or through other paths. Connectivity is computed on
demand in workspace coordinates over visible vector paths, using a tolerance-sized grid hash and
a breadth-first walk, so it does not compare every pair and does not scan on pointer movement.
Tolerance is `CONNECT_TOLERANCE_MM = 0.05` mm: larger than the 0.01 mm Clipper grid and 0.02 mm
flattening, smaller than a real gap. Open paths connect by their two endpoints; a closed outline
has no ends, so any of its vertices may connect. Colour is never consulted.

**Operation reassignment.** `apps/desktop-ui/src/lib/pathReassign.ts` moves paths in one project
draft. Every path of an object moves: the object's `layer_id` changes (no split, same id). Some
paths move: the object is split, the copy holding exactly those paths is inserted right after it
on the target layer, and paths, `path_paint` and `nodes` are subset together. Text/shape objects
(with a `source`) are refused because their outlines are a recipe result; image layers are
refused. Properties offers **Move to Cut / Score / Engrave** (Engrave = the Fill layer, vector
fill), and the Layers panel's **Assign** moves picked paths too. If a layer of the requested kind
does not exist, one is created with the same defaults as Rust's `Layer::new`. Layers are never
deleted automatically, matching the existing layer lifecycle; an object whose every path moves is
moved whole, so an import group is not left empty.

**Undo/redo.** The whole reassignment is one `mutate` call, so it is one history entry however
many paths or target layers it touched. Undo restores the previous project snapshot (and clears
the pick, as undo always clears selection); redo reapplies it. Covered by Vitest tests.

**Save/reopen.** `VectorData.path_paint` is `Option<Vec<PathPaint>>` with `#[serde(default,
skip_serializing_if = "Option::is_none")]`; the frontend mirror is optional. It is written into
`project.json` inside `.mlp` and loads back (tested at the common type and `.mlp` round-trip
level). Older projects have no field and load as before; `schema_version` stays 1.

**Toolpath ownership.** The planner and toolpath tests build a project with one object on Cut,
Score or Fill, generate the moves, then change only `layer_id` (exactly what a reassignment does)
and check that the old move kind is gone, the new one is present, and for the two outline
operations that the drawn length is identical. The UI tests separately prove the split keeps
every path exactly once.

**Performance.** SVG grouping is one linear pass over the imported paths. Connectivity is built
only when **Select connected** is pressed, O(paths + touching endpoints) with the grid hash,
instead of a quadratic scan; nothing runs on pointer movement. Path reassignment touches only the
selected objects and is O(paths moved).

## Workflow correction (2026-12-08)

`scripts/agent-status.ps1` reported `Task : (no agent/TASK.md)` although the file existed. The
cause was in the shared parsers in `scripts/agent-common.ps1`: `Get-AgentTitle` only accepted a
level-one `# heading`, and `Get-AgentField` only accepted `**Name:**`, while the current task file
starts with a plain title line and uses `Status: IN PROGRESS`. The title was therefore null and
the status script printed the same message it uses for a missing file.

- `Get-AgentField` now reads `Name: value`, `- Name: value`, `**Name:** value` and
  `**Name**: value`.
- `Get-AgentTitle` keeps the heading first, then falls back to the first ordinary line, skipping
  blank lines, headings, list items, table rows, HTML and known metadata fields.
- New `Get-AgentTaskAssessment` distinguishes the four states: file missing, file present with
  no title, title present with no status, and valid.
- `agent-status.ps1` prints a different line for each state (it no longer says "no
  agent/TASK.md" when the file exists) and its Next hint matches: create a task, fix the title,
  add a Status line, or continue/hand off.
- `agent/TASK.md` is marked `Status: COMPLETE` for this handoff, so the status now reads
  `SVG colour import and path operation assignment [COMPLETE]`.
- Regression test: `scripts/agent-workflow.test.mjs` runs `agent-status.ps1` against all four
  states, the last one using the current plain-line structure (no `#` heading, plain `Status:`).

The SVG implementation was not changed by this correction.

## Follow-up UX correction (2026-12-08)

Real-UI testing confirmed the colour preservation, grouping and Objects-panel reassignment, and
found two usability problems.

**1. Colour groups all started on Score.** `addObjects` now reads the group's dominant source
colour and assigns it only when it is *exactly* a MakerLaser operation colour:
`operationForSvgColour` in `lib/pathReassign.ts` compares (ignoring case) against Cut `#FF4D4D`,
Score `#4D8DFF` and Engrave `#3DDC84` (the Fill layer) - the same values as
`LayerKind::default_color()` and the layer colour constants. Every other colour, including one
that is merely close (`#FF0000` against Cut), keeps the existing non-destructive **Score**
default. There is deliberately no nearest-colour or hue mapping, so an arbitrary colour can
never silently become a full-power Cut. The Objects panel still shows the SVG swatch separately
from the layer dot.

**2. Path picking was undiscoverable and unreliable.** Path selection is now an explicit mode
(`pathMode` in the project store), entered by the new **Paths** button in the tool strip,
**Select paths** in Properties, or Alt+click (kept as the shortcut). While the mode is on, a
click on the canvas is hit-tested in plain TypeScript against the world-space outlines
(`hitPath` in `lib/pathSelection.ts`): nearest path wins, exact overlaps pick the topmost, the
tolerance is 8 screen pixels converted through the zoom, closed paths the SVG filled are also
hittable from inside, transformed objects are tested in world millimetres, and locked objects
are skipped. A plain click picks, Shift/Ctrl follows the existing additive convention, picked
paths stay cyan, and Esc, V, Done or an Objects-list selection leaves the mode. **Select
connected** and **Move to Cut / Score / Engrave** work from the pick and remain one undo step.
The canvas hint and the Properties panel both explain the mode.

## Files changed

| File | Change |
|---|---|
| `packages/geometry/src/svg_paint.rs` | **New.** Inherited paint style, visibility rules, CSS colour parsing and normalisation, with tests |
| `packages/geometry/src/svg_import.rs` | Resolves and records per-path paint through the tree, `use` and `symbol`; `SvgImportResult.path_paint`; colour tests |
| `packages/geometry/src/lib.rs` | Exposes `svg_paint` |
| `packages/common/src/objects.rs` | `PathPaint` type and optional `VectorData.path_paint`; serialisation tests |
| `packages/common/src/lib.rs` | Re-exports `PathPaint` |
| `apps/rust-core/src/commands/import_cmds.rs` | One object per colour group, `objects` response, grouping tests |
| `packages/project/src/cam.rs` | Planner ownership test after a layer move |
| `packages/project/src/toolpath.rs` | Cut -> Score -> Fill -> Cut ownership tests |
| `packages/project/src/mlp.rs` | `.mlp` save/load of colour metadata |
| `apps/desktop-ui/src/types/domain.ts` | `PathPaint`, `path_paint`, `ImportedArtwork.objects` |
| `apps/desktop-ui/src/lib/pathSelection.ts` | **New.** Path refs, colour helpers, world paths, grid-hash connected paths |
| `apps/desktop-ui/src/lib/pathReassign.ts` | **New.** Operation targets, layer factory, path moves/splits |
| `apps/desktop-ui/src/state/projectStore.ts` | `pathSelection`, pick/connected/reassign/assign actions, `addObjects`, history clearing |
| `apps/desktop-ui/src/lib/actions.ts` | Import adds all colour groups as one undo step |
| `apps/desktop-ui/src/canvas/WorkspaceCanvas.tsx` | Alt+click path picking, cyan highlight, Transformer hidden during a pick, hint |
| `apps/desktop-ui/src/components/PropertiesPanel.tsx` | SVG colour swatches, picked-path actions (Cut/Score/Engrave, Select connected, Clear), layer assignment |
| `apps/desktop-ui/src/components/LayersPanel.tsx` | **Assign** moves picked paths |
| `apps/desktop-ui/src/components/ToolsPanel.tsx` | **Paths** button to enter/leave path mode |
| `apps/desktop-ui/tests/pathSelection.test.ts` | **New.** Connectivity and colour helpers |
| `apps/desktop-ui/tests/pathReassign.test.ts` | **New.** Splitting, whole moves, refusals, targets, layer creation |
| `apps/desktop-ui/tests/projectStore.test.ts` | Path pick, reassignment undo/redo, `addObjects`, save/reopen |
| `docs/import.md`, `docs/canvas-interactions.md`, `docs/project-format.md`, `docs/api.md`, `docs/architecture.md`, `docs/user-guide.md` | Document the behaviour and format |
| `scripts/agent-common.ps1` | Task title/status parsing and `Get-AgentTaskAssessment` |
| `scripts/agent-status.ps1` | Distinguishes missing, untitled, unstated and valid tasks |
| `scripts/agent-workflow.test.mjs` | Regression test for the four task states |
| `agent/TASK.md` | Status marked COMPLETE for the handoff |
| `CHANGELOG.md`, `STATUS.md` | Handoff entries |

## Tests added or changed

- `packages/geometry/src/svg_paint.rs`: equivalent colour forms, clamping, none/transparent,
  currentColor and paint-server fallback, unknown names, default black fill, stroke+fill,
  zero-width/transparent stroke, visibility, style precedence, units.
- `packages/geometry/src/svg_import.rs`: two stroke colours, equivalent representations,
  style-attribute colour, inherited group colour, `stroke="none"`, `fill="none"`, visible fill,
  stroke+fill, black and white, no explicit colour, hidden/transparent paint, `use` inheritance.
- `packages/common/src/objects.rs`: `path_paint` absent from old/plain JSON, round trip.
- `apps/rust-core/src/commands/import_cmds.rs`: grouping order, fill-only joins its colour,
  colourless group, missing paint entry, group names.
- `packages/project/src/cam.rs`: object id moves from the Score operation to Cut.
- `packages/project/src/toolpath.rs`: Cut -> Score, Score -> Fill, Fill -> Cut, old moves gone,
  new moves present, same drawn length for outline operations.
- `packages/project/src/mlp.rs`: `.mlp` save/load keeps `path_paint` and layer membership.
- `apps/desktop-ui/tests/pathSelection.test.ts`: path identity, colour helpers, world transforms,
  rectangle/chain connectivity, same-colour separation, 0.04 vs 0.06 mm tolerance, closed paths,
  unknown start; plus hit testing on the four segments of a rectangle, disconnected same-colour
  segments, nearest and exactly overlapping lines, transformed objects, zoom-scaled tolerance,
  locked-object filtering, closing-line distance, and interior clicks on filled vs unfilled
  closed shapes.
- `apps/desktop-ui/tests/pathReassign.test.ts`: subset split with paint/nodes alignment, whole
  object move, already-on-target no-op, no empty group, text/shape and Image-layer refusal, bad
  indices, multi-target with no lost or duplicated path, layer reuse/creation; plus canonical
  Cut/Score/Engrave colour mapping, case-insensitive matching, and unrelated or near colours not
  being guessed.
- `apps/desktop-ui/tests/projectStore.test.ts`: additive path picks, object select clears them,
  one undo step for reassignment with undo/redo, `addObjects` as one step, save/reopen; plus
  automatic Cut/Score/Engrave assignment of canonical colours (and Score for an unrelated one),
  manual reassignment after an automatic import in one undo step, path-mode picking by canvas
  point, additive toggle, Done returning to object selection, locked-object refusal,
  transformed-object hits and normal selection leaving the mode.
- `scripts/agent-workflow.test.mjs`: `agent-status.ps1` reports a missing TASK.md, an existing
  file with no title, a title with no status, and the current plain-line structure as a valid
  task (`SVG colour import and path operation assignment [COMPLETE]`); it never says the file is
  missing when it exists.

## Validation commands and results

| Command | Result |
|---|---|
| `scripts/agent-verify.ps1` (full), final run after the UX correction | **PASS** (11 checks, 157.3 s, 2026-12-08) |
| `cargo test --workspace --no-fail-fast` | PASS (649 tests) |
| `npm run ui:test` | PASS (70 files, 1448 tests) |
| `npm run agent:test` | PASS (14 workflow tests) |

The full run covered Rust format, check, tests and clippy; UI typecheck, tests, lint and build;
the agent-workflow self-tests; the documentation check; and `git diff --check`. Details are in
agent/VALIDATION.md; raw logs are in agent/logs/.

## Safety review

- Machine control touched: NO
- Stop / Alarm / Unlock / authentication / readiness / single connection weakened: NO. No
  machine, connection, send-API or safety code was changed.
- Laser output or motion affected: NO for a given layer assignment. Reassignment only changes
  which existing layer owns geometry, exactly like moving an object between layers by hand; all
  output still goes through the existing planner, toolpath, safety and G-code pipeline with its
  existing limits.
- Hardware validation claimed: NO

## Required hardware tests

None. This build changes SVG import, vector selection and project operation assignment only.
agent/HARDWARE_TEST.md records NOT APPLICABLE for that reason.

## Hardware validation status

**NOT APPLICABLE** (no machine-control or laser behaviour changed; no hardware test performed
or claimed).

## Known limitations

- CSS `<style>` rules and class selectors are not resolved; only presentation attributes, the
  `style` attribute and inherited values are. Gradient/pattern paints use only a `url(...)`
  fallback colour; markers are ignored. Partial alpha is used to decide visibility but is not
  blended, and uncommon named colours are treated as no colour.
- A shape with both a visible stroke and fill is still imported once as its outline; both colours
  are recorded but there is no separate fill geometry (unchanged import behaviour).
- Connected selection treats every vertex of a closed outline as a connection point and the two
  ends of an open path; it is computed on demand, not maintained as geometry is edited.
- Path reassignment refuses text/shape objects that carry a `source`; a split object is plain
  vector artwork. Layers are never deleted automatically, so an emptied layer stays until the
  user removes it.
- Path selection is a canvas gesture (Alt+click) with no path rows in the Objects list, and the
  pick itself is not saved in the project (the colour metadata and layer assignment are).
- No real-machine test was performed; none is required for this change.

## Git status

At handoff (nothing committed; branch unchanged):

```text
 M CHANGELOG.md
 M STATUS.md
 M agent/HARDWARE_TEST.md
 M agent/HISTORY.md
 M agent/REPORT.md
 M agent/TASK.md
 M agent/VALIDATION.md
 M scripts/agent-common.ps1
 M scripts/agent-status.ps1
 M scripts/agent-workflow.test.mjs
 M apps/desktop-ui/src/canvas/WorkspaceCanvas.tsx
 M apps/desktop-ui/src/components/LayersPanel.tsx
 M apps/desktop-ui/src/components/PropertiesPanel.tsx
 M apps/desktop-ui/src/components/ToolsPanel.tsx
 M apps/desktop-ui/src/lib/actions.ts
 M apps/desktop-ui/src/state/projectStore.ts
 M apps/desktop-ui/src/types/domain.ts
 M apps/desktop-ui/tests/projectStore.test.ts
 M apps/rust-core/src/commands/import_cmds.rs
 M docs/api.md
 M docs/architecture.md
 M docs/canvas-interactions.md
 M docs/import.md
 M docs/project-format.md
 M docs/user-guide.md
 M packages/common/src/lib.rs
 M packages/common/src/objects.rs
 M packages/geometry/src/lib.rs
 M packages/geometry/src/svg_import.rs
 M packages/project/src/cam.rs
 M packages/project/src/mlp.rs
 M packages/project/src/toolpath.rs
?? agent/history/
?? apps/desktop-ui/src/lib/pathReassign.ts
?? apps/desktop-ui/src/lib/pathSelection.ts
?? apps/desktop-ui/tests/pathReassign.test.ts
?? apps/desktop-ui/tests/pathSelection.test.ts
?? packages/geometry/src/svg_paint.rs
```

## Recommended next step

Review the diff and try it in `npm run dev`: import a multi-colour SVG, check that each colour is
its own object with a swatch and that an exact operation colour starts on its operation, press
**Paths** (or Alt+click a path), click paths at a couple of zoom levels, Shift/Ctrl-add one, press
**Select connected**, move the pick to Cut, Score and Engrave, undo and redo, press Esc, then save
and reopen. Then commit and merge on `svg-colour-import` following the project's normal Git
workflow.
