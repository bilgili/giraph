# Notes: proven-variable-reads

## Task 4.2: index of `skinny` at `fe91152f`

The two runs index the committed tree of `skinny` at `fe91152f5b27` with `giraph index --rev fe91152f -o <file>`. The first run uses a debug binary of `02682b2` (the HEAD before this change). The second run uses a debug binary of this change.

| Measure | Before (`02682b2`) | After | Change |
|---|---|---|---|
| Delta size (bytes) | 16,291,054 | 16,588,713 | +297,659 (+1.83 %) |
| Delta records (lines) | 117,578 | 120,173 | +2,595 |
| `READS` edges | 0 | 2,567 | +2,567 |
| New dependency rows | 0 | 28 | +28 |

The `READS` edges by source kind: 2,024 from a `Function`, 483 from a `Method`, and 60 from a `Class`. Each target is a `Variable` node. 789 edges cross a file.

Every other record of the delta is the same before and after. The comparison sorts the records of both deltas, removes the `READS` edges, and compares the result. The only difference is 28 new dependency rows. So the change adds no `CALLS` edge and removes no edge.

### The new dependency rows

Each of the 28 rows comes from an import statement on the binding chain of a read. The probe rule of `python-proof-coverage` allows these rows. A call of the same name gives the same rows. Examples:

- `tests/test_qt_dialogs.py` reads `dialogs.sys`. `dialogs.py` holds `import sys`, so the resolver probes `sys.py` and `sys/__init__.py` under each package root.
- `tests/test_spv_cache_hit.py` reads `vk_compute.subprocess` and `vk_compute.shutil`. `vk_compute.py` imports both modules.
- `src/skinny/metal_wavefront.py` line 1488 imports `MATERIAL_TYPE_FLAT` from `skinny.renderer`. `renderer.py` line 83 imports that name from `skinny.material_pack`.
- `tests/test_record_drain_metal.py` reads `EXECUTION_WAVEFRONT`, which `renderer.py` line 41 imports from `skinny.params`.
- `src/skinny/gfx/__init__.py` reads `VulkanBackend` after a function-scope import from `skinny.gfx.vulkan`. `vulkan/__init__.py` imports it from `skinny.gfx.vulkan.backend`. The target is a class, so the read gives no edge.

### `MAX_FRAMES_IN_FLIGHT` in `renderer.py`

`renderer.py` line 145 holds `MAX_FRAMES_IN_FLIGHT = 2`. The graph has a `READS` edge to its `Variable` node from four methods of `Renderer`:

| Method | Lines of the reads | Form |
|---|---|---|
| `_init_gpu` | 3179, 3194, 3213 | call argument |
| `_create_descriptors` | 3230, 3236, 3244, 3247 | keyword argument value, operand |
| `poll_pick_result` | 5994 | comparison (`self._pick_frame_count < MAX_FRAMES_IN_FLIGHT + 1`) |
| `_execute_vulkan_frame` | 9108 | operand (`(f + 1) % MAX_FRAMES_IN_FLIGHT`) |

`request_scene_pick` names `MAX_FRAMES_IN_FLIGHT` only in a comment (line 5982). So it gives no edge, which is correct. Before this change the graph found only the call-argument reads, as `USAGE` edges by name.

### Ten spot checks

Each row is one `READS` edge from a random sample (seed 7). The line numbers come from the source files under `src`, `tests`, and `scripts` of the `skinny` checkout. Each line is inside the span that the graph gives for the source node.

| Source node | Target `Variable` | Read |
|---|---|---|
| `scripts/guiding_variance_sweep.py` `_build_renderer` | `TATTOO_DIR` of the same file | line 235, keyword argument value |
| `tests/test_wavefront_kernel_names.py` `test_shared_constants_have_one_owner` | `WF_LIGHT_BOUNCES` of `src/skinny/wavefront_driver.py` | line 156, `wd.WF_LIGHT_BOUNCES` through `from skinny import wavefront_driver as wd` |
| `tests/test_sppm_state.py` `test_sppm_accum_spectral_stride_is_20` | `SPPM_ACCUM_STRIDE` of `src/skinny/wavefront_layout.py` | line 146, comparison, through a module-level import |
| `src/skinny/vk_wavefront.py` `WavefrontBdptPass.__init__` | `WF_BDPT_WALK` of `src/skinny/wavefront_driver.py` | line 1816, tuple in a list |
| `tests/test_headless_gizmo.py` `TestGizmoDragOnScene.renderer_and_ctx` | `TATTOO_DIR` of the same file | line 58, keyword argument value |
| `src/skinny/metal_wavefront.py` class `MetalWavefrontBdptPass` | `WF_STREAM_CAP_BDPT` of `src/skinny/wavefront_driver.py` | line 1044, class body `STREAM_CAP = WF_STREAM_CAP_BDPT` |
| `tests/metal_cleanup_child.py` `_mode_render` | `_N` of the same file | lines 103, 110, 111, operand |
| `src/skinny/renderer.py` `Renderer._build_pipeline_for_current_graphs` | `EXECUTION_MEGAKERNEL` of `src/skinny/params.py` | line 2594, comparison, through `renderer.py` line 43 |
| `src/skinny/ui/qt/windows/material_graph.py` `_out_port_pos` | `NODE_W` of the same file | line 128, call argument |
| `src/skinny/mesh_cache.py` `lookup_cached_mesh` | `_TAG` of the same file | lines 119, 131, 144, 155, f-string interpolation |

The sample also held `Renderer._init_gpu` to `DISTANT_LIGHT_STRIDE` (line 3073, operand) and `scripts/nis_chart_parity.py` `_disk_to_square` to `PI` (lines 51 to 59, operand). Both are correct. No checked edge is wrong.

## Review fixes: index of `skinny` again

The review of `aa040df` found header reads in the wrong scope (W2 to W5), a lambda in a comprehension (W1), and the reader of a property setter (W6). The same command indexes `skinny` at `fe91152f` with a debug binary of the fixes.

| Measure | `aa040df` | With the fixes | Change |
|---|---|---|---|
| Delta size (bytes) | 16,588,713 | 16,615,413 | +26,700 |
| Delta records (lines) | 120,173 | 120,406 | +233 |
| `READS` edges | 2,567 | 2,794 | +227 |
| New dependency rows | 0 | 6 | +6 |

The `READS` edges by source kind are now 2,195 from a `Function`, 488 from a `Method`, and 111 from a `Class`. 832 edges cross a file. No `CALLS` edge and no other edge changes. `skinny` has no call in a lambda in a comprehension.

The fixes add 230 edges and remove 3:

- A decorator of a top-level definition now gives a read. Before, the read was at module level and gave no fact. Example: `@pytest.mark.parametrize("flavor", [M.USD, M.MTLX])` in `tests/pbrt/test_material_resolve.py` line 53 gives two edges from the test function. A decorator of a top-level class gives an edge from that class, for example `@needs_pyav`.
- A decorator of a method now reads from the method, not from the class. The 3 removed edges from `TestCameraOverrideCarriesUp`, `TestHeadlessEncoding`, and `TestGpuInfo` return as 5 edges from their decorated methods (`@needs_renderer`, `@needs_pyav`, `@needs_vulkan`).
- The 6 new dependency rows come from `@sp.shader` with `from skinny import slangpile as sp`. `slangpile/__init__.py` holds `from .api import (...)`, so an import statement names `slangpile/api`.

The four readers of `MAX_FRAMES_IN_FLIGHT` do not change.

### The symbol-table oracle

The review oracle checks each `READS` edge against the symbol table of CPython for the source definition. Before and after the fixes it flags the same 8 edges as `WRONG?`. Each of the 8 edges is correct:

- 4 edges from a class body read an alias. `class MetalWavefrontBdptPass` holds `WALK_MODES = _WF_WALK_MODES`, and `metal_wavefront.py` line 45 imports `WALK_MODES as _WF_WALK_MODES`. The oracle looks for the name of the target, which the class assigns. The same holds for `BDPT_MAX_VERTS` in both files and for `REC_VERTEX_STRIDE` in `vk_wavefront.py`.
- 2 edges from `_ensure_path` read `MATERIAL_TYPE_FLAT` in a generator expression (`metal_wavefront.py` line 1491). The function imports the name at line 1488. The oracle sees a free variable of the generator and not an import.
- 1 edge from `build_scene_graph_pane._on_add_light` reads `SUPPORTED_LIGHT_TYPES` (`ui/panel/windows.py` line 155). The outer function imports the name at line 68.

The count of edges that the oracle cannot see (an alias, a dotted name, a default, a decorator) goes from 367 to 597. The new decorator reads cause this growth. The oracle also flags the header reads of the review probes, because it looks up a default in the symbol table of the function. Each of these probe edges agrees with design D3. Examples: `def p_default_shadow(LIMIT=LIMIT)` reads the module `LIMIT`, and `class K3(A)` reads the module `A`.
