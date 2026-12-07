SVG colour import and path operation assignment
Status: COMPLETE
Created: 2026-12-07 22:13
Branch: svg-colour-import
Base commit: 1b38127
Owner: user / OpenCode
Objective
Improve MakerLaser's SVG workflow so imported SVG colour information is preserved and useful for laser operation assignment, and users can select individual vector paths or connected sets of paths and reassign them between Cut, Score and Engrave operations inside MakerLaser.

The goal is to make externally prepared SVGs practical without requiring users to perfectly separate or recreate geometry before import.

Evidence
Current desired workflow based on real MakerLaser use:

SVG artwork may contain multiple stroke/fill colours intended to represent different laser operations.
MakerLaser should preserve enough colour information on import to distinguish those groups.
After import, the user should be able to select an individual vector path or a sensible connected/continuous set of paths.
Selected geometry should be movable between Cut, Score and Engrave operations without editing the source SVG externally.
MakerLaser's operation/layer model should become authoritative after import. SVG colour is useful import metadata/grouping, not a permanent requirement for machine behaviour.
No machine-control defect is involved in this task.

Scope
Inspect the repository before changing code and determine the current architecture for:

SVG parsing/import;
vector/path representation;
SVG style parsing;
imported object/layer creation;
Cut / Score / Engrave operation representation;
canvas hit testing and selection;
multi-selection;
connected-path detection if any already exists;
layer/operation reassignment;
undo/redo;
project serialization/deserialization;
existing import tests and SVG fixtures.
Prefer extending existing abstractions rather than adding a parallel SVG/object model.

Relevant areas may include Rust SVG/import/common/project code and desktop UI canvas/state/property/layer code, but the repository is the source of truth.

Requirements
1. Preserve SVG colour information during import
For vector geometry, preserve the effective visual colour needed for useful grouping.

Correctly investigate and handle at least:

explicit stroke="#...";
explicit fill="#...";
style="stroke:...; fill:...";
inherited styles from parent <g> or equivalent elements where supported by the existing parser;
common CSS colour formats already supported by the SVG stack;
stroke="none";
fill="none";
black;
white;
duplicate colours expressed in different but equivalent syntax;
opacity where relevant to determining whether something is visibly stroked/filled;
elements with both stroke and fill.
Do not write an incomplete ad-hoc SVG/CSS parser if the repository's SVG library already resolves effective styles.

Normalise equivalent colours where practical so, for example, different representations of the same RGB colour do not create unnecessary separate groups.

Preserve backwards compatibility with SVGs that have no useful colour information.

2. Colour-aware imported grouping
Imported geometry with distinguishable SVG colours should remain distinguishable in MakerLaser after import.

Do not automatically assume a universal semantic meaning such as:

red always means Cut;
blue always means Engrave;
black always means Score.
Colour should identify/group related imported geometry.

If the existing MakerLaser layer architecture naturally supports creating separate layers/groups per source colour, use it where appropriate.

If not, preserve colour metadata in the smallest clean extension that allows later operation assignment.

Avoid exploding an SVG into huge numbers of meaningless layers due to insignificant formatting/style differences.

3. Import assignment UX
Provide a practical way for the user to see that different colours/groups were imported.

Where it fits naturally with the existing UI, expose:

a colour swatch;
source colour/group identity;
associated operation/layer.
The user should be able to assign a colour group to:

Cut;
Score;
Engrave.
If MakerLaser already has layer/operation controls that can do this once geometry is grouped correctly, reuse them rather than creating a duplicate assignment interface.

4. Individual path selection
Users must be able to select an individual imported vector path/line from the canvas even when it originated inside a larger imported SVG.

Selection must:

use existing canvas selection conventions;
clearly indicate the selected geometry;
not alter geometry;
work at useful zoom levels;
preserve existing object selection behaviour;
avoid making bitmap/image imports behave like vector paths.
Do not break existing double-click editing or other established canvas interaction.

5. Connected/continuous path selection
Add a convenient way to select a continuous/connected set of vector paths.

"Connected" should be based on geometric endpoint connectivity, not merely SVG colour.

Investigate the existing geometry tolerances and coordinate system and use an appropriate small tolerance rather than requiring floating-point endpoints to be bit-identical.

Expected examples:

four touching line segments forming a rectangle can be selected as one connected set;
a chain of touching segments can be selected together;
physically separated geometry of the same colour must not be considered connected merely because its colour matches;
nearby but non-touching paths outside the tolerance remain separate;
closed paths behave sensibly.
Prefer an interaction consistent with existing MakerLaser selection patterns. Examples could include double-click, modifier selection, context action, or a "select connected" command. Choose the approach that best fits the existing UI after inspecting it.

Document the chosen interaction.

6. Multi-selection
Where existing architecture permits, support normal additive/toggle selection of multiple vector paths using the desktop convention already used by MakerLaser.

Do not invent an inconsistent modifier model.

7. Reassign selected geometry
Once one or more vector paths are selected, the user must be able to change their operation to:

Cut;
Score;
Engrave.
Use MakerLaser's existing operation/layer model.

Reassignment must:

preserve the geometry exactly;
not duplicate geometry;
remove/reassign it cleanly from the previous operation/group;
retain selection where sensible;
update the canvas appearance immediately;
update generated toolpaths according to the new operation;
not require reimporting the SVG.
If the architecture associates operation settings with layers rather than paths, implement reassignment in a way consistent with that model, such as moving selected geometry to an existing compatible layer or creating a new appropriate layer.

Do not create a second competing operation system.

8. Empty groups/layers
If moving selected paths leaves an automatically created import group/layer empty, handle it cleanly according to MakerLaser's existing layer lifecycle.

Do not unexpectedly delete intentionally user-created empty layers if the architecture distinguishes them.

9. Undo/redo
The following actions must participate correctly in existing undo/redo:

path operation reassignment;
connected-set reassignment;
any layer/group creation or cleanup caused by reassignment.
One Undo should restore the complete logical operation where practical rather than requiring one undo per individual path.

Redo must restore it again.

10. Project persistence
Save/reopen must preserve:

geometry;
operation assignment;
relevant colour/import grouping metadata;
layer membership;
ordering where significant.
Existing MakerLaser project files must remain loadable.

Avoid a project schema change unless actually necessary. If a schema change is required, provide backwards-compatible deserialization/migration according to existing repository conventions.

11. Toolpath integrity
Operation reassignment must affect actual generated output correctly.

Tests should establish that geometry moved from Engrave/Score to Cut, for example, appears under the Cut operation/toolpath and is no longer emitted through the old operation.

Do not rely only on canvas colour changes as proof of reassignment.

12. SVG semantics
Treat stroke and fill deliberately.

Investigate what MakerLaser currently means by vector engraving versus filled engraving.

Do not blindly convert every SVG fill into an outline or every stroke into a filled region.

Preserve current successful import behaviour unless this task intentionally improves it and tests demonstrate the new behaviour.

Where an SVG element has both visible stroke and visible fill, determine from the existing import architecture whether these become:

distinct pieces of laser geometry;
one object with both representations;
or another existing representation.
Document the chosen behaviour and avoid silently dropping visible geometry.

13. Performance
SVGs with hundreds or thousands of paths should remain usable.

Connected-path selection should avoid obviously quadratic whole-document scans on every pointer movement.

Compute connectivity on demand or use existing spatial indexing/geometry structures where appropriate.

Do not prematurely build a complex graph/index if ordinary MakerLaser-sized SVGs do not require one.

Safety requirements
No machine-control behaviour changes are required.

Do not modify:

FluidNC connection ownership;
machine connection code;
Stop;
Alarm;
Unlock;
framing safety;
laser power validation;
phone authentication;
phone machine-control APIs.
Generated Cut/Score/Engrave output must continue through the existing project/toolpath pipeline and existing safety controls.

The rules in SAFETY.md remain authoritative.

Exclusions
Do not:

implement phone job progress in this task;
redesign the entire layer panel;
replace the SVG parsing library without strong evidence it is necessary;
add arbitrary CSS/browser rendering as a substitute for deterministic SVG import;
make SVG colour directly control laser power or speed;
hard-code one universal colour-to-operation convention;
implement bitmap colour separation;
create a second operation/layer architecture;
perform unrelated UI redesign;
commit, push, merge or change branches.
Acceptance criteria
SVG vector stroke/fill colour information required for grouping survives import.
Equivalent colours are normalised sufficiently to prevent obvious duplicate groups.
Multi-colour SVG geometry remains distinctly identifiable after import.
SVGs without meaningful colours continue importing successfully.
Individual imported vector paths can be selected.
A geometrically connected set of vector lines/paths can be selected conveniently.
Same-colour but disconnected geometry is not incorrectly treated as connected.
Selected geometry can be reassigned between Cut, Score and Engrave.
Reassignment changes actual operation/toolpath ownership, not merely visual styling.
Geometry does not move, distort, disappear or duplicate during reassignment.
Undo restores a reassignment correctly.
Redo reapplies it correctly.
Save/reopen preserves the result.
Existing projects remain compatible.
Existing SVG import tests continue to pass.
Existing non-SVG selection/editing behaviour continues to pass.
No machine-control behaviour changes.
Full agent validation passes.
Required automated tests
Add representative SVG fixtures/tests covering at least:

two different stroke colours;
equivalent colour representations normalising appropriately;
style-attribute colour;
inherited group colour where supported;
stroke="none";
fill="none";
visible fill;
visible stroke plus fill;
black geometry;
an SVG with no useful explicit colour;
separated geometry sharing one colour;
connected line segments with minor floating-point endpoint variation;
nearby but unconnected line segments;
closed paths;
individual path selection;
connected-set selection;
additive/multi-selection according to existing UI conventions;
Cut → Score reassignment;
Score → Engrave reassignment;
Engrave → Cut reassignment;
multi-path reassignment as one logical operation;
undo of reassignment;
redo of reassignment;
save/reopen preservation;
existing project compatibility;
actual toolpath ownership/output after reassignment;
no duplicate or lost geometry;
existing SVG behaviour that must remain backward compatible.
Use compact, human-readable SVG fixtures where possible.

Do not weaken existing tests merely to make the new implementation pass.

Run the canonical full validation with:

.\scripts\agent-verify.ps1

Required hardware tests
None: this task does not change machine-control or laser behaviour.

agent/HARDWARE_TEST.md should record NOT APPLICABLE with the reason that this build changes SVG import, vector selection and project operation assignment only.

Do not claim laser-machine testing was performed or required for this task.

Relevant files or architecture
OpenCode must discover the exact paths before implementation.

Pay particular attention to existing areas responsible for:

SVG import/parsing;
vector geometry/model types;
layers and operation kinds;
canvas selection/hit testing;
property/layer controls;
undo/redo/history;
project persistence;
toolpath generation;
SVG/import fixtures and UI tests.
Record the discovered architecture in agent/REPORT.md.

Final reporting
Write the result to agent/REPORT.md and the machine checklist to agent/HARDWARE_TEST.md.

Run scripts/agent-verify.ps1 in full mode.

Then run or satisfy the requirements checked by scripts/agent-finish.ps1.

The final report must explicitly state:

how effective SVG colours are obtained and normalised;
how stroke and fill are represented;
how imported geometry is grouped;
the interaction used for individual and connected-path selection;
the endpoint tolerance/algorithm used for connectivity;
how operation reassignment works internally;
how undo/redo treats reassignment;
how save/reopen preserves it;
how toolpath ownership was tested;
performance considerations;
files changed;
tests added;
full validation result;
any remaining SVG/CSS compatibility limitations.
Stop without committing, pushing, merging or changing branches.