## Index of `skinny` at `fe91152f` (task 5.3)

The "before" index uses the installed binary giraph 1.0.1. The "after" index uses the debug build of this change. Both commands read only the committed tree of `skinny`. The counts include only the edges from a node of a `.py` file.

| Count | 1.0.1 | This change | Difference |
|---|---:|---:|---:|
| `CALLS` edges | 5,589 | 8,820 | +3,231 |
| `USAGE` edges | 46,637 | 38,611 | −8,026 |
| `IMPORTS` edges | 2,820 | 3,690 | +870 |
| Dependency rows | 26,156 | 22,810 | −3,346 |
| Dependency rows that name a file of the repository | 1,574 | 2,218 | +644 |
| Dependency rows with call text (`(`, a space, `,`, or `=`) | 2,068 | 0 | −2,068 |

The change adds 3,231 `CALLS` edges and removes no `CALLS` edge of 1.0.1. The new `IMPORTS` edges come from the import statements below the top level. The new rows that name a repository file come from the scoped imports and from the receiver rule, which reads the files of the base classes.

## Spot check of ten new `CALLS` edges

The script took every 323rd new edge in sorted order. A reader checked each edge against the source of `skinny` at `fe91152f`.

| Caller | Target | Rule | Source | Correct |
|---|---|---|---|---|
| `examples/render_turntable.py` `main` | `HeadlessRenderer` (`src/skinny/headless.py`) | D1, class with a body that `ns_class_safe` rejects | `with HeadlessRenderer(args.width, args.height) as r:` | Yes |
| `SceneTools.scene_bind_material` | `SceneTools._structural` | D2, `self` in the same class | `return self._structural(write)` | Yes |
| `render_session.build_scene_state` | `_CameraProj` | D1, `@dataclass(frozen=True)` class | `camera = _CameraProj(` | Yes |
| `Renderer.enable_online_training` | `Renderer._neural_scene_bounds` | D2, `self` in the same class | `self._neural_scene_bounds()` | Yes |
| `build_scene_graph_pane._repopulate.collect` | `scene_graph.type_icon` | D3, import in the enclosing function `build_scene_graph_pane` | `from skinny.scene_graph import find_node_by_path, type_icon` | Yes |
| `StorageBuffer.__init__` | `UniformBuffer._find_memory_type` | D1, a call through the class name | `UniformBuffer._find_memory_type(` | Yes |
| `TestStreamingReframe.test_reframe_on_streaming_complete` | `Renderer._poll_usd_streaming` | D3 and D1, function import and a call through the class name | `from skinny.renderer import Renderer` .. `Renderer._poll_usd_streaming(stub)` | Yes |
| `test_metal_fc_layout._reflect_fc` | `backend_select.metal_available` | D3, import inside the function | `from skinny.backend_select import metal_available` | Yes |
| `test_the_negative_control_reports_the_omitted_global` | `recording_compute.RecordablePass` | D1, `@dataclass(frozen=True)` class | `control = rec.RecordablePass(` | Yes |
| `TestMethodCall.test_method_on_object` | `slangpile.api.compile_module` | D3, import inside the method, then the re-export of `slangpile/__init__.py` | `from skinny import slangpile as sp` .. `sp.compile_module(mod)` | Yes |

All ten edges name the definition that the call site names.

## Index after the review fixes

The review of commit `9e11460` found wrong proofs (W1 to W8), a missed proof (M1), a gap in the `IMPORTS` edges (S1), and two performance faults (P1, P2). The fixed build indexes `skinny` at `fe91152f` again.

| Count | 1.0.1 | Commit `9e11460` | Fixed build |
|---|---:|---:|---:|
| `CALLS` edges | 5,589 | 8,820 | 8,820 |
| `USAGE` edges | 46,637 | 38,611 | 38,611 |
| `IMPORTS` edges | 2,820 | 3,690 | 3,690 |
| Dependency rows | 26,156 | 22,810 | 22,810 |

The fixed build loses no `CALLS` edge of 1.0.1. It also loses no `CALLS` edge of commit `9e11460`, and it adds none. The code of `skinny` has none of the patterns of W1 to W8, M1, or S1.

An earlier fixed build lost one correct edge: `PlaybackClock.normalized` to `PlaybackClock.set_normalized`. The property getter and the setter `normalized` have one QN. The receiver check counted the bindings of `self` by QN and found two. The check now counts the bindings of each `def` node. A test pins this case.

## TLA+ model (task 5.2)

`sany` parses `design.tla` with no error. `tlc` with `design.cfg` (mode `fixed`) gives 734,832 states and 2,268 distinct states. `TypeOK`, `FoldEqualsFull`, `ProvenIsTrue`, `KeepsV101Proofs`, and `NoCallSiteProbe` hold.

## Mapping notes

- The default `Lang::scope_binding` reads the definitions, as `lexical` did. Design D3 says "no binding" for the default. A default of "no binding" removes the nested definitions of TypeScript, so the default keeps the old step. It also stops the walk when two keys have the QN `scope.name`.
- Rule 3 of D5 compares locations (`pkg/sub`) and not dotted names. `Mod` already holds the package directory. A dotted name needs the package root of each importer. The check reads the root list that the resolution of an absolute import reads already.
- The name guard of D5 rule 1 also rejects `<`, `>`, and a backtick.
- The receiver rule reads the class body of a TypeScript class from the definitions and from `FileFacts::class_fields`. A class field that is no Method definition (`r = 1`, `r: () => void;`) binds its name with no proof, so the rule does not look in the bases for that name.
