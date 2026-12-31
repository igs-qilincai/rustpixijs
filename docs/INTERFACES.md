# Interfaces

How scene, views, resources and renderer work together. The types are in `rpixi-core/src/interface`, and their
documentation has the details. The contract tests in `interface/contract` show every rule at work. They also run in the
browser: `node tests/visual/run.mjs test -p rpixi-core --lib`.

## Overview

| Concern | Types | Owned by |
|---|---|---|
| Nodes | `NodeId`, `NodeKind`, `Scene` | `Scene` |
| What a node draws | `View`, its contexts, `Structure`, `Placement` | the node |
| Shared content | `Resources`, `SharedResource`, `ChangeNotifier`, `Observers` | `Scene`; content outside of the table by whoever holds the `Rc` |
| Textures | `TextureLibrary`, `TextureId`, `TextureDescriptor`, `Texture` (a frame in a source) | `Scene` |
| What is drawn | `InstructionSet`, `ElementDesc`, `ElementKey`, `SectionKind`, `RenderGroups` | `Scene`; one set per render group |
| Vertex formats | `BatchMaterial`, `MaterialId`, `VertexLayout` | the renderer (`Extensions`) |
| Custom drawing | `PipeId`, `Payload`; `CustomPipe` and `FilterPipe` in `rpixi-render/src/registry.rs` | the renderer (`Extensions`) |
| Drawing | `Renderer`, `RenderFrame`, `RenderOptions`, `CaptureOptions`, `RendererInfo`, `RenderError` | the application |
| GPU memory and numbers | `GpuResources`, `Clock`, `RenderStats` | the renderer |
| Styles, effects, shaders | `FillStyle`, `StrokeStyle`, `Effects`, `Mask`, `Filter`, `Shader`, `ShaderOverrides`, `UniformGroup`, `Geometry`, `Buffer`, `State` | whoever uses them |
| Events | `EventMode`, `HitArea`; `FederatedEvent`, `EventHandler`, `SceneEvents` in `rpixi::events` | `Scene`, as a shared resource |
| The program | `App`, `Context`, `Services`, `Ticker`, `AppRenderer` in `rpixi::app` | whoever runs it: `run` for a window, `WebApp` for a canvas, or a test |

Nothing in `rpixi-core` names a type of wgpu. Nothing requires `Send`.

## A frame

`Scene::update` runs these steps, then any number of renderers draw `Scene::render_frame`:

```text
onRender            callbacks get &mut Scene and the time since the last frame
maintain            every shared resource may move or drop its content, once per update
collect             new versions, notifiers and texture sizes mark the views that depend on them
prepare(&mut self)  layout or pose, bounds, placing children      changed views, parents first
inherit             transforms, tint, alpha, blend modes          all nodes, no view involved
validate(&mut self) vertices, glyphs; reports Structure           changed views
emit(&self)         all views of a render group                   if the structure of the group changed
  or update(&self)  by key                                        views that ran validate
sections            bounds and filters of sections
────────────────────────────────────────────────────────────────────────────────────────────────
Renderer::render    reads InstructionSet::pending, uploads what is new, divides into batches
```

- **Changed** means: accessed through `Scene::view_mut`, reported by a `ChangeNotifier`, the node got or lost a child,
  or something changed that the view has read from its context. Reading is subscribing. A text that never reads its
  alpha is not validated when it fades.
- **Values from `prepare` and `validate`:** what was read in `prepare` runs `prepare` and then `validate`. What was read
  only in `validate` runs only that.
- **New structure:** remembered until the group is emitted, however often `validate` runs in between.
- **Resources that are there from the start:** `Scene::new` adds what the nodes of `rpixi-core` need, which is
  `GradientTextures`. Everything else, such as an atlas, has to be inserted by whoever needs it.
- **Queries** (`local_bounds`, `view_contains`) collect changes and run `prepare` for the parents, the node and
  everything below it. They report with the next frame.
- **Callbacks:** a node that gets its first `onRender` during that step runs it from the next frame on. A callback
  cannot call `Scene::update`: the call reports `FrameErrorKind::UpdateInCallback` and changes nothing, and the frame
  that the callback belongs to goes on.
- **The root of a frame** can be any node. It is drawn as if it had no parent: its own transform, alpha, tint and
  visibility count, but not what it would inherit, and not the `Placement` that the view of its parent gives it. Views
  see the same in `world_transform`.
- **Several canvases:** an application that shows several roots calls `Scene::update` for each of them, so all steps,
  including `maintain`, run several times per displayed frame. Resources cannot count frames in `maintain`. What is
  freed after a while has to go by time.

## Who may change what

| | Scene | Textures | Resource content | Resource version | Instructions |
|---|---|---|---|---|---|
| `onRender`, events, application | yes | yes | yes | yes | |
| `SharedResource::maintain` | | yes | yes, also move and remove | yes | |
| `View::prepare` | placement of its children | yes | yes, only add | no | |
| `View::validate` | | yes | yes, only add | no | |
| `View::emit`, `View::update` | | | | | its own |
| `View::removed` | | yes | give up what the view used | no | |
| Renderer | | add and destroy its own targets | | | |

- **Versions** are the business of the resource. Borrowing mutably is no change. A version that changes after
  `collect` is reported as `FrameErrorKind::LateVersion`, and the views run again in the next frame.
- **Textures:** new pixels reach the renderer in the same frame. A new size reaches the views that looked at the
  texture in the same frame if it changes before `collect`, otherwise in the next one.
- **Several resources at once:** each is borrowed on its own, and the texture library is separate, so `validate` can
  hold the font library, the atlas and the textures mutably. Borrowing one twice is an error, not a panic.
- **The atlas** compacts in `maintain` and nowhere else, then changes its version. All texts that used it validate in
  the same frame, without a new layout. Between two `maintain` it only grows. `removed` gives glyphs free, but does
  not move anything.
- **Uploading ahead (M6a):** `Scene::preload` runs `prepare` and `validate` for a node outside of a frame, also if it
  is hidden or has no parent. It neither maintains resources nor touches the instructions of the scene, and a
  structure that `validate` reports is still new in the next frame. The result contains temporary instructions, from
  which `Renderer::upload` finds the textures and buffers.

## Instructions

- **Coordinates and colors:** vertices are in local coordinates, colors straight and without tint. The renderer applies
  transform, tint, alpha and `round_pixels` from `NodeState`, so moving or fading a node changes no element.
- **Structure:** number, order and keys of elements, vertex count, indices, blend mode, material, topology, sections and
  children. **Not structure:** positions, texture coordinates, colors, extra data, textures, payloads, points of polygon
  masks. If a new texture does not fit into its batch, the renderer divides again without another `emit`.
- **Updates** can come in any order. The order of `emit` is the fastest.
- **Children:** `EmitContext::child` inserts one. Those that were not inserted follow after the view. This is so for
  every view, also for those that do not expect any: `View::accepts_children` only decides whether the scene warns.
  Render layers refuse them, and so do views whose `View::refuses_children` says so. That is for particle containers,
  where PixiJS throws.
- **Masks:** a `Sprite` as an alpha mask works with its texture alone. It masks even if it is not renderable, culled or
  in a hidden container, and its tint, its alpha and its children do not count. All other masks consist of what can be
  seen of them. If a mask is hidden itself with `Scene::set_visible`, a sprite does not mask at all, or cuts out its
  area if the mask is inverse.
- **Sections** are nested. The core opens those for color masks, masks and filters around a node. Views can open
  polygon masks and isolated sections. Children cannot be inside of an isolated section, because its elements are drawn
  without the alpha of the node.
- **Changes** are found by revisions, not by flags that someone resets. Several renderers can draw one scene, and a
  renderer that missed a frame, or replaces one that lost its device, reads everything.
- **Several scenes with one renderer:** ids of textures and groups only mean something to the library and the
  `RenderGroups` that they came from. `TextureLibrary::id` and `RenderGroups::id` tell those apart, and every new
  instance has another number. A renderer keeps its copies for each of them until `watch` says that the owner is gone.
- **Vertex formats:** the default vertex has 24 bytes: position, texture coordinates, straight color, texture index
  and rounding. A `BatchMaterial` defines another one with its shader and packs the vertices itself, from the element
  and its `extras`, directly into the memory that will be uploaded. This covers the second color of Spine and the
  lines of graphics-smooth, whose attributes are partly positions and partly directions.
- **Transforms of render groups** lead to the closest cached group, or else to the root group. The transform of the root
  itself leads to the target, and `RenderOptions::transform` replaces it as in PixiJS. Several renderers can therefore
  show different parts of the same frame. Views still see the transform of the root in their world transform.
- **No loops:** the scene refuses whatever would make a node a part of itself, be it as a child or through masks, in any
  number of steps. Renderers can follow `Instruction::Group` without looking for loops.
- **Filters that follow a node:** `Filter::follow` names one, for example the sprite that moves the map of a
  displacement filter. `Section::followed` then has its transform for each filter, from the coordinates of the node to
  those of the render group, like `Section::bounds`. Filters get it as `FilterPass::followed`. The node may be hidden
  and is not drawn because of this. Moving it lists the section as changed.
- **Cached groups** keep their texture and its bounds until the application asks for a new one with
  `Scene::update_cache` or `Scene::set_cache`. Changes of the content alone do not show, as in PixiJS. The scene still
  keeps instructions and `RenderGroup::bounds` up to date, so that every renderer can draw the texture at any time.
- **Several calls per frame:** `Renderer::render` and `Renderer::capture` can be called any number of times for one
  displayed frame, with other roots and targets each time, also from event handlers and tickers. They take effect in the
  order of the calls. A renderer only forgets a group that is no longer in `RenderGroups`, not one that a call left out.
  To draw into the screen more than once, turn off `RendererOptions::auto_present` and call `WgpuRenderer::present` at
  the end. `Context::render` does this and the following.
- **The resolution** of a frame has to be that of its target. For a texture, pass the one of its descriptor to
  `Scene::update`.
- **Capturing** sends everything to the GPU before it returns, so the image shows the frame as it is at that moment. The
  future borrows neither renderer nor scene, and both can go on. It ends with an error if the device is lost or the
  renderer is destroyed first.
- **New targets** are transparent, so drawing with `clear: None` into one that nothing was drawn into yet is defined.
- **Parts of a target:** `RenderTarget::Texture` can have a frame, in logical units of the first mipmap level like
  `TextureFrame::frame`. `RenderTarget::from(&texture)` takes that of a `Texture`, as PixiJS does. The scene begins in
  the corner of the frame and is cut off at its edges, but clearing concerns the whole texture.
- **Destroyed textures** have no layout, but `TextureLibrary::last_size` still knows how large they were, so that what
  shows them can keep its size as in PixiJS. It remembers the last 4,096.
- **Lost devices:** the texture library keeps the pixels of all textures except those that only exist on the GPU. A new
  renderer uploads them when it first draws them. Render targets have to be drawn again.

## When rules are broken

Nothing panics. Everything in this table is reported in `FrameReport::errors` or returned as an error.

| Mistake | Effect |
|---|---|
| Invalid or deleted `NodeId` | `SceneError::UnknownNode`, the scene stays as it is |
| A node that is no child of the other one, or an index that is too high | `SceneError::NotAChild` or `SceneError::Index`, the scene stays as it is |
| Key used twice by a node | The first element stays |
| `update` with an unknown key or a new structure | The group is emitted again in the same frame |
| Section not ended, or ended without a begin | Ended after the view, or ignored |
| Lengths or indices that do not fit | The element is left out |
| A node that is no child, or a child inserted twice | Ignored |
| A node inside of itself, also through masks | `SceneError::Cycle`, the scene stays as it is |
| Too many levels | `SceneError::TooDeep`, the scene stays as it is. `MAX_DEPTH` limits all of them, `MAX_NESTED` render groups, masks, nodes with a mask, and views other than sprites and graphics |
| A child for a render layer or for a view that refuses them | `SceneError::NoChildrenAllowed`, the scene stays as it is |
| A layer that is none | `SceneError::NotALayer`, the scene stays as it is |
| A child for a view that does not expect any | Drawn after the view, with one warning in the log |
| Transforms with NaN or infinity | Passed on as they are |
| A filter that follows a deleted node | It gets no transform |
| Deleted texture | Elements stay, but the renderer leaves them out |
| Missing or borrowed resource | `ResourceError`; the view runs again when the resource is added |
| Unregistered pipe or material | Left out and logged by the renderer |

## Requirements of Spine

From `crates/rpixi-spine/EVALUATION.md`. The sketch in `contract/paper/spine.rs` uses all of them except 11 and 16,
which `callbacks.rs` and `removal.rs` test.

| | Requirement | Fulfilled by |
|---|---|---|
| | Views need not be `Send` | No bound anywhere |
| 1 | `&mut self` in `prepare` and `validate` | `View` |
| 2 | Validate before every update | Order of the frame; `update` only gets views that ran `validate` |
| 3 | Many elements with keys | `ElementKey`, chosen by the view |
| 4 | Update of vertices, colors and texture | `UpdateContext::element` |
| 5 | Local coordinates, `roundPixels` | `NodeState` |
| 6 | Second color per vertex, not premultiplied | `MaterialId::TWO_COLOR` with `ElementDesc::extras` |
| 7 | `u32` indices, borrowed slices | `GeometryRef::Mesh` |
| 8 | Child between two elements | `EmitContext::child` |
| 9 | `&self` for bounds and hits; advancing marks as changed | `View::bounds`, `View::contains_point`; advancing goes through `Scene::view_mut`. `Spine::hit_test` has to be split when the view is written: the update in `prepare`, the query in `contains_point` |
| 10 | Access to the concrete type | `Scene::view`, `Scene::view_mut` |
| 11 | Time in `onRender` | `OnRenderContext::delta_ms` |
| 12 | Premultiplied pages, filters, wrapping per axis | `AlphaMode`, `SamplerStyle` |
| 13 | Placing children | `PrepareContext::place_child`; the own transform, alpha and visibility of the child apply on top |
| 14 | Polygon mask around a child | `EmitContext::begin_polygon_mask`, points updated by key |
| 15 | World transform in `prepare` | `ViewContext::world_transform`, computed on demand |
| 16 | Notification on removal | `View::removed` |

## Requirements of text

From `crates/rpixi-text/EVALUATION.md`, sketched in `contract/paper/text.rs`.

| | Requirement | Fulfilled by |
|---|---|---|
| 1 | Bounds are current when read | `Scene::local_bounds` runs `prepare` with all resources |
| 2 | Several resources mutable at once | `TrackedResources::get_mut`, `ViewContext::textures` |
| 3 | Versions, separate for fonts and atlas | `SharedResource::version`; fonts are read in `prepare`, the atlas only in `validate` |
| 4 | Glyphs do not move during a frame | `SharedResource::maintain` |
| 5 | Inherited alpha and blend mode | `ValidateContext::alpha` and `blend`, `EmitContext::begin_isolated` |
| 6 | Partial updates | `TextureLibrary::write` |
| 7 | Format of pages | `TextureDescriptor::format`. R8 pages also need a material, because the default shader reads a color |
| 8 | Colors of masks and color glyphs | Color per element or vertex: the fill color, or white with its alpha. Tint and alpha are in `NodeState` |
| 9 | Shared fill and stroke types | `FillStyle`, `StrokeStyle`. `rpixi-text` replaces its own join and miter types when text is drawn |
| 10 | Resolution, but not world scale | `ViewContext::resolution`, read in `validate` |
| 11 | Family, weight and style of fonts | Not part of these interfaces: `rpixi_text::FontDescriptor` exists, and the asset loader fills it |
| 12 | Count of rasterized glyphs | `Counters::glyph_rasterizations`, passed on to `RenderStats` |

## Sketches of the other views

All in `contract/paper`, none needed a change of the interface: `graphics.rs` (a context shared by several nodes,
triangles computed once), `mesh.rs` (batched, and with its own shader through a pipe), `particles.rs` (a pipe with a
buffer that changes in every frame), `effects.rs` (masks, filters, color masks, cached groups), `materials.rs` (two
colors, smooth lines). `Sprite` is real code in `scene/sprite.rs`.

## Differences to PixiJS

They are in `DEVIATIONS.md`.

## The renderer

`rpixi-render/src/registry.rs` belongs to line (b). `CustomPipe`, `FilterPipe` and the contexts that they get are final,
see "What is final": they can get more fields and methods, but what is there stays. Line (b) may change the rest.
Other lines only write pipes, filters and materials against it, from W3 on:

- **Textures:** `PipeContext::texture` returns the view and the sampler for a `TextureId`, `PipeContext::scratch` a
  texture for intermediate results. Line (b) implements `TextureProvider` for both, or replaces the trait with its own
  type; the methods of `PipeContext` should stay.
- **Coordinates:** `CustomItem::transform` followed by `TargetInfo::projection` leads from the coordinates of a node to
  clip space. The first contains `RenderOptions::transform`, the second the offset of textures that only hold a part,
  such as the inputs of filters and the textures of cached groups.
- **Clearing in the middle of a frame**, like `renderer.clear` in a render container of PixiJS: `CustomPipe::draw` gets
  a `DrawPass`, which dereferences to the pass of wgpu. `DrawPass::clear` clears color, depth and stencil, each only if
  asked. `CustomPipe::clears` has to announce it, because everything drawn before has to be stored then. Pipelines and
  bind groups have to be set again afterwards.
- **Parts of a target:** the viewport is set when a pass begins. Scissors and copies have to add `TargetInfo::origin`.
- **Filters:** `FilterPass` has the backdrop, the area that the input covers and the size of the whole frame.
  `FilterPass::begin` takes care of clearing and of the masks around the filter.

The trait `Renderer` only has what an application needs from every renderer. Line (b) adds the following to its own
type:

- **Reading back** an existing texture. Like `capture`, it returns straight alpha. Textures with `AlphaMode::Straight`
  are not divided by alpha again.
- **Resizing** the window or canvas, with its resolution.
- **Textures of other GPU code** that are bound to a `TextureId` of the library.

Shaders and pipelines:

- **Constants:** `Shader::overrides` replaces the values of `override` declarations in WGSL, for filters and meshes that
  come in several variants. Every set of values has its own pipeline, so they are not for what changes all the time.
  An unknown name or a value that is not finite is an error of the draw call.
- **State:** `State::DEFAULT_2D` is `State.for2d()` of PixiJS, which writes no depth. `State::default()` is `new State()`,
  which does.
- **Targets:** `RenderTarget::texture(id)` is a whole texture, `RenderTarget::from(&texture)` the frame of one.
- **Textures of other code:** `bind_texture` and `unbind_texture` need the library that the id belongs to.

## The application

`App` in `rpixi::app` owns a scene, a renderer and `Services`: ticker, assets, fonts, a texture pool, the background
color and tasks. It lends them as a `Context` to everything that runs between two updates of the scene:

| | Signature |
|---|---|
| Event handlers | `FnMut(&mut Context<'_>, &mut FederatedEvent)` |
| Callbacks of the ticker | `FnMut(&mut Context<'_>, &Tick)` |
| Ends of tasks | `FnOnce(&mut Context<'_>, T)` |

These are final. `Context`, `Tick` and `Frame` can get more fields, and `Context` and `Services` more methods.
`Context::scene` and `Context::app` are separate, so both can be borrowed at once. `onRender` gets no `Context`, because
nothing can be drawn there.

A call of `App::frame` does this:

```text
Assets::update      adds what has arrived to the library and to the fonts
tasks               those that can go on, and their callbacks
Ticker              callbacks by priority, if it was started and time has passed
  LOW                 Scene::update of the stage, Renderer::render into the screen
  UTILITY             callbacks after drawing
present             once, if anything was drawn into the screen
```

- **Drawing at once:** `Context::render` takes any node and target. It updates the scene with that node as the root, the
  resolution of the target and a `delta_ms` of 0, and then draws. The node becomes a render group and `onRender` runs
  below it, as in PixiJS. Errors, counters and `needs_frame` of the update are in the report of the next frame.
  A frame always updates the stage again before it is drawn. `generate_texture` and `capture` work alike. Whoever draws
  without frames gets the report from `Services::take_report`.
- **Hidden nodes:** `Context::render` does nothing then, as in PixiJS. `generate_texture` and `capture` return
  `RenderError::Hidden` for now, because there is no result. W3 (d) settles that together with `extract`: an empty
  picture is planned, as in PixiJS.
- **Work that takes longer:** `Context::spawn` takes a future, such as a capture or assets, and calls a function with the
  result and a new context. The future has no access to the scene, and frames go on in the meantime.
  `Services::cancel` ends the wait.
- **Whoever runs an `App`** calls `App::frame` while the ticker is started. Between frames, `App::wake_by` tells when
  `App::run_tasks` has something to do. Everything else, such as input, goes through `App::with`, which shows what was
  drawn. `App::settled` waits for all tasks without drawing.
- **Time** comes from `RendererOptions::clock`, for the ticker as well. With a `ManualClock`, every call of `App::frame`
  is one step of exactly known length, and nothing happens while the clock stands still.
- **The ticker** has the rules of PixiJS: callbacks are told of at most 100 ms unless `Ticker::set_min_fps` changes that,
  the time before `Ticker::start` does not count, and new callbacks come after those with the same priority.
  `Ticker::count` leaves out the drawing of the stage.
- **The screen:** `Context::resize` changes it and tells the texture pool. Then the stage has to be drawn, which the next
  frame does if the ticker runs, and `Context::render_stage` at once.
- **Fonts** are a resource of the scene, `rpixi_text::font::FontLibrary`, because text needs them in `View::prepare`.
  `Context::with_fonts` lends them. Their version changes with every face that is added or removed.
- **Assets** with a platform or parsers of one's own come with `AppOptions::assets`.
- **Tests and tools** that drive an application step by step can use `App::context` instead of `App::with`.
- **Without a GPU:** `App::with_renderer` takes `testing::TestRenderer`, which records what is drawn.

W3 (d) adds input, `resizeTo`, recovery from lost devices and the rest of `Application`. So far, `run` and `WebApp` end
if drawing fails.

## Work lines of W2

Each line needs only the frozen types and the test tools in `interface/testing`, not the results of the others.

| Line | Files | Uses | Tested with |
|---|---|---|---|
| (a) scene, hit testing | `rpixi-core/src/{scene,hit_test}` | `View` and contexts, `InstructionWriter`, `InstructionSet`, `RenderGroups`, `Resources`, `Effects`, `HitArea`, `EventMode` | `RecordingRenderer`, the contract tests |
| (b) renderer | `rpixi-render` | `Renderer`, `RenderFrame`, `InstructionSet` (read), `TextureLibrary` (read, targets), `BatchMaterial`, `Shader`, `UniformGroup`, `Geometry`, `State`, `GpuResources`, `RenderStats` | `FrameBuilder`, read back pixels |
| (c) graphics | `rpixi-core/src/graphics` | `View`, `Observers`, `ElementDesc`, `FillStyle`, `StrokeStyle`, `Counters` | `RecordingRenderer` with the present `Scene` |
| (d) assets | `rpixi/src/assets` | `TextureLibrary`, `TextureDescriptor`, `Texture`, `TextureFrame` | the library itself |

`RecordingRenderer` keeps copies like a real renderer and fails if a change was not listed. That tests (a) and (c) for
the mistakes that only show up on a GPU.

Line (a) is done. Besides the contracts, its `Scene` has render layers, sorting, hit testing and notifications for the
application. Of culling, it has the `culled` flag of each node, but nothing sets it yet.

Lines (c) and (d) are done as well. Assets return an SVG file as a `Texture` or, with `parseAsGraphicsContext`, as a
`GraphicsContext` of line (c).

### Properties of the scene

1. **One test changes scenes at random** and compares every frame with a new scene that has the same content:
   `a_changed_scene_shows_the_same_as_a_new_one`. It takes 300 scenes in every run. After changes of the scene, it has
   to pass with many more: `RPIXI_SEEDS=0..20000 cargo test --release -p rpixi-core --lib a_changed_scene`. A failure
   names the seed.
2. **Static scenes are not walked.** The cost of a frame depends on what changed, not on the number of nodes. In Chrome
   on an Apple M4 Pro, 100,000 sprites take 0.0 ms if nothing changed, 0.07 ms if 1 % moved, 3.5 ms if all moved and
   7 ms if 1 % was deleted and as many added. Another texture for 10,000 sprites takes 0.6 ms, or 1 ms if they keep
   their size. These are the times of the changes and of `Scene::update`. To measure them again, run
   `node tests/visual/run.mjs test --release -p rpixi-core --test scene_speed -- --include-ignored`.
3. **Masks of another render group** are drawn in the right place, with transform, tint and alpha relative to the group
   of the node that uses them. The same goes for nodes in layers.
4. **`SceneError::TooDeep`** limits the nesting, so that no scene overflows the 1 MB stack of a browser, not even in a
   debug build. Native debug builds need slightly more, and have at least 2 MB in every thread that Rust starts.
   Renderers need the stack only for nested render groups, and there are at most `MAX_NESTED` of them.
5. **Masks without a parent** are told `removed` when the last node that uses them is deleted or gets another mask.
6. **Masks that are used in layers** cost no more than drawing them does.

## What is final

W2 cannot change anything in `rpixi-core/src/interface`, except for these approved corrections, which follow PixiJS:

- `Pattern` has a `space`. `Pattern::new` gives it the defaults of `FillPattern`, which are `Repetition::Repeat` and
  `TextureSpace::Global`.
- `Gradient` keeps the order of its color stops. Whoever draws it sorts them by offset without changing the order of
  equal ones, as `addColorStop` does, and surrounds a radial gradient with the color of the last one in the list.

W2.5 made the corrections that were planned before W3. Now the same holds for `Context`, `EventHandler`,
`TickerCallback`, `Filter`, `Shader`, `UniformGroup`, `Geometry`, `State`, `CustomPipe`, `FilterPipe` and their contexts:

- `EventHandler` and `notify_listeners` get a `Context` instead of a scene. `SceneEvents::on` takes a closure without a
  box, and `SceneEvents::on_with` also options, like `add` and `add_with` of the ticker.
- `Shader` has `overrides`, and `State` the two defaults of PixiJS.
- `SceneError` has all errors of the scene, including those that were a `ChildError`.
- `UniformGroup`, `Geometry`, `Filter` and the traits for pipes were enough as they are. `UniformValue` and
  `ShaderResource` can still get new variants.
