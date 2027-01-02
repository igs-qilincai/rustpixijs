# Deviations from PixiJS

rpixi follows the behavior of PixiJS 8.24.0. Where upstream is clearly wrong and a small fix changes no reference
picture, rpixi fixes it. Where upstream throws, hangs or runs out of memory, rpixi returns an error or skips the input.
Every deviation is listed here and confirmed in review.

## Fast global bounds of a nested render group

- **Upstream:** `getFastGlobalBounds` called on a render group inside another one applies the transform of that group
  twice: first relative to the parent group, then again as part of its world transform
  (`src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts`).
- **rpixi:** applies it once, so that the result matches where the content is drawn.
- **Example:** a nested group at x = 100 with children that are 100 wide spans x 100 to 200. Upstream returns
  200 to 300.
- **Ported test:** "should measure correctly multiple children" in
  `src/scene/container/__tests__/getGlobalFastBounds.test.ts` expects the corrected values.

## Fast global bounds of a render group with effects

- **Upstream:** if a render group inside another one has a mask or a filter, `getFastGlobalBounds` adds its bounds to
  those around it without its transform (`src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts`).
- **rpixi:** applies the transform, as for groups without effects.
- **Example:** a nested group at x = 100 with a mask that is 50 wide spans x 100 to 150. Upstream returns 0 to 50 for
  everything around that group.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/fast_bounds.rs` do.

## Fast global bounds with a bounds area

- **Upstream:** `getFastGlobalBounds` adds a `boundsArea` with its world transform to bounds that are relative to a
  render group, which counts that group twice, and masks of the node do not limit it.
- **rpixi:** treats it like the content that it replaces, as `getGlobalBounds` does in both.
- **Example:** a node with an area that is 30 wide spans x 100 to 130 if its render group is at x = 100. Upstream
  returns 200 to 230.
- **Ported test:** the two cases with a `boundsArea` in
  `src/scene/container/__tests__/getGlobalFastBounds.test.ts` have no transform on the group and stay the same. The
  tests in `crates/rpixi-core/tests/scene/fast_bounds.rs` cover the rest.

## Local bounds with a new bounds area

- **Upstream:** `getLocalBounds` keeps its old result when a node gets another `boundsArea`, until something below it
  changes, because that is a plain property (`src/scene/container/container-mixins/measureMixin.ts`).
- **rpixi:** the new area counts at once.
- **Example:** `node.getLocalBounds()` is the area after `node.boundsArea = area`, even if it was called before.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/bounds.rs` do.

## Transform of a node with an origin

- **Upstream:** `setFromMatrix` ignores the `origin`, which then applies on top of the matrix (`decompose` in
  `src/maths/matrix/Matrix.ts`). `reparentChild` and `replaceChild` use it, so they move such a node.
- **rpixi:** the position makes up for the origin as it does for the pivot, so that the node has the given transform.
  The origin itself stays, as in PixiJS.
- **Example:** a node with the origin (50, 50) and a rotation of 90 degrees stays where it is when it gets another
  parent. Upstream moves it by (100, 0).
- **Ported test:** "should preserve origin when using setFromMatrix" in
  `src/scene/container/__tests__/Container.test.ts` stays the same. The tests in
  `crates/rpixi-core/tests/scene/properties.rs` and `children.rs` cover the rest.

## Emptying a render layer

- **Upstream:** `detachAll` does not ask for new instructions, unlike `detach`, so the picture stays as it was until
  something else changes (`src/scene/layers/RenderLayer.ts`).
- **rpixi:** the next frame draws the nodes at their own places.
- **Example:** a node that a layer draws on top of its siblings is among them again right after `detachAll`.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/layers.rs` do.

## Alpha of captured pictures

- **Upstream:** `getPixels` returns premultiplied colors on WebGL and straight ones on WebGPU, where a 2D canvas divides
  them by alpha (`src/rendering/renderers/gl/texture/GlTextureSystem.ts`, `gpu/texture/GpuTextureSystem.ts`).
- **rpixi:** `Renderer::capture`, `read_texture` and `read_screen` return straight RGBA on every backend. Textures with
  `AlphaMode::Straight` were never premultiplied, so they are not divided.
- **Example:** half transparent red reads as 128, 0, 0, 128 on WebGL upstream, and as 255, 0, 0, 128 on WebGPU and
  everywhere in rpixi.
- **Ported test:** the cases of `src/rendering/renderers/__tests__/Extract.test.ts` with translucent pixels expect the
  divided colors. `captures_have_straight_alpha` in `crates/rpixi-render/tests/gpu/calls.rs` covers backgrounds.

## Saving captured pictures

The application exports PNG images and PNG data URLs on both platforms. PixiJS also offers JPEG and WebP with a
quality setting for images and data URLs. On the desktop `extract_download` creates a new file and returns an error
if the name is taken. On the web it clicks a temporary link, as in PixiJS. The browser decides whether to allow the
download. A successful call there means that the download was requested.

## Translucent background colors

- **Upstream:** `BackgroundSystem.colorRgba` and `renderer.clear` pass straight colors to the GPU, although the target holds
  premultiplied ones. The result is brighter than the color, and has channels above alpha.
- **rpixi:** `RenderOptions::clear`, `CaptureOptions::clear` and `registry::Clear` take straight colors too, and the
  renderer multiplies them by alpha, except for textures with `AlphaMode::Straight`. Opaque and fully transparent black
  backgrounds are the same in both.
- **Example:** with a background of red and alpha 0.5, the target holds 128, 0, 0, 128. Upstream it is 255, 0, 0, 128,
  which looks like opaque red on a black page.
- **Ported test:** none covers this. `invisible_roots_only_clear` in `crates/rpixi-render/tests/gpu/targets.rs` and
  `drawing_goes_on_after_clearing` and `straight_targets_get_straight_colors` in `clears.rs` next to it do.

## Mesh hit testing follows the triangles drawn

PixiJS 8.24.0 `Mesh.containsPoint` in `src/scene/mesh/shared/Mesh.ts` advances one vertex at a time
in a triangle list and three at a time in a strip. rpixi advances three in a list and one in a strip.
It alternates the winding of consecutive strip triangles and starts a new strip at the restart index.
The difference affects input handling only.

Two examples reproduce the error with consecutive indices or without an index buffer.

| Topology | Local positions in drawing order | Pixel center | PixiJS hit | rpixi hit |
| --- | --- | --- | --- | --- |
| Triangle list | (0,0), (10,0), (0,10), (30,0), (40,0), (30,10) | (15.5,2.5) | yes | no, in the gap |
| Triangle strip | (0,0), (10,0), (0,10), (10,10) | (8.5,8.5) | no | yes, in the second triangle |

`crates/rpixi-core/src/objects/mesh/tests.rs` covers both examples, collapsed triangles, invalid indices,
draw ranges, interleaved vertex data and primitive restart. In
`crates/rpixi-render/tests/gpu/mesh_views.rs`, `hits_follow_the_drawn_triangles` checks those pixel centers
against the hit test in both the batcher and the mesh pipe.

## Degenerate and resized meshes

In PixiJS 8.24.0, constructing a `RopeGeometry` with no points asks for a negative index count.
With one point the default scale gives NaN texture coordinates. At that scale, adding a third point
to a two-point rope and calling `update()` retains the original four vertices and six indices
(`src/scene/mesh-simple/RopeGeometry.ts`). rpixi draws no triangles for fewer than two points, keeps
texture coordinates finite, and updates the vertex and index counts together as points are added
or removed.

Four coincident corners give NaN vertices in `src/scene/mesh-perspective/PerspectivePlaneGeometry.ts`.
`PerspectiveMesh::set_corners` returns an error and keeps the last valid projection. Both cases are
covered by `crates/rpixi-core/src/objects/mesh/surface_tests.rs`.

## Depth without a depth test

- **Upstream:** what has `depthMask` but no `depthTest` writes depth on WebGPU, but not on WebGL, where the test also turns
  off writing (`src/rendering/renderers/gpu/pipeline/PipelineSystem.ts`). That concerns meshes with a `new State()` of
  their own. Sprites, graphics and other meshes use `State.for2d()`, which has no `depthMask`.
- **rpixi:** nothing is written without the test, on any backend.
- **Example:** two meshes at depth 0, the upper one with a depth test and the lower one with a `new State()` without
  one. On WebGPU upstream the upper mesh disappears.
- **Ported test:** none covers this. `depth_and_culling_follow_the_state` in `crates/rpixi-render/tests/gpu/shaders.rs`
  does.

## Blending with several color attachments

PixiJS can enable individual outputs of a fragment shader on WebGL2 with `drawBuffers` and blend a color
while overwriting an integer ID. wgpu 31 sets the active attachments at the start of a pass. When a device
lacks `INDEPENDENT_BLEND`, all attachments in that pass must have identical blending and write masks.
The renderer changes passes when consecutive batches or meshes write different numbers of outputs.
It preserves their order, depth, stencil and multisample contents without drawing a triangle twice.

On those devices, use consecutive fragment locations starting at zero. Writing both a blended color and
an integer ID in one draw returns an error, since integer targets cannot enable blending. Disabling blending
supports both outputs together. On all devices, a multi-color shader needs literal output locations so that the
renderer can tell which colors to preserve. The tests in `crates/rpixi-render/tests/gpu/attachments.rs`
check these cases against `GlRenderTargetColorAttachments.test.ts`, including the capability-dependent error.

In the development runs with wgpu 31, Metal and WebGPU reported `INDEPENDENT_BLEND`. The test verified
both the blended pixel and the exact ID of 42. WebGL2 lacked the flag. The same test verified that the
draw was rejected with a specific error and that clearing the integer attachment still worked.

## Depth copies and shader reads on WebGL2

PixiJS can copy depth between framebuffers in WebGL2. The wgpu WebGL2 backend exposes neither
a depth blit nor a way to sample multisampled depth. `WgpuRenderer::copy_depth_texture` returns an
attachment error for that combination, including a pending canvas. On Metal and WebGPU it reads
sample zero. All three backends copy regions from single-sample sources and preserve the destination's
stencil and any depth outside the clipped rectangle. Copy the screen before `present` with
`auto_present` disabled.

In wgpu 31 the GLSL writer rejects `textureLoad` on `texture_depth_2d`. A float view with no sampler
can silently read zero because WebGL2 leaves depth textures with linear filtering. For a WebGL2 shader,
bind a `DepthOnly` view as `image: texture_2d<f32>` and declare `imageSampler: sampler`. Let the renderer
bind the nearest sampler. Read `textureSampleLevel(image, imageSampler, uv, 0.).r` at the pixel center.
Use the global names directly in the call, keeping `Sampler` as the suffix of the image name.
The renderer rejects unpaired loads, sampler overrides and forwarding the image through a helper.
Metal and WebGPU support `textureLoad` on `texture_depth_2d`.

Sampling an attached aspect also requires a read-only binding and the device capability
`READ_ONLY_DEPTH_STENCIL`. WebGL2 cannot sample stencil. The regression tests in
`crates/rpixi-render/tests/gpu/depth.rs` check the capability errors, clipped copies, resize and reuse
after reopening the renderer. The three single-sample copy scenes ran on Metal, WebGPU and WebGL2.
The two multisampled copies and the read-only scene ran on Metal and WebGPU.

## Shader locations and vertex formats

PixiJS infers some vertex formats from its shader declarations. Rust requires a `VertexFormat` for
each attribute. When the stride is zero the renderer rounds the format's byte width up to a multiple
of four. A missing input reports its name.
The WGSL parser reads both direct parameters and fields of input structs, including aliases up to
16 levels. Use literal locations for vertex inputs and multiple color outputs. Constant expressions
for those locations return a diagnostic. The shader tests compare the parser with Naga.

## Empty texture trim

PixiJS `TextureMatrix.update` in `src/rendering/renderers/shared/texture/TextureMatrix.ts` divides by the trim
width and height even if either is zero. That can send non-finite UV coordinates to the shader. In rpixi,
`TextureMatrix` returns `None` for an empty trim. The test `empty_trim_has_no_uv_mapping` covers both axes.

## Clamping a tiled atlas frame

In PixiJS, two tiling sprites with the same texture share its `textureMatrix`, including `clampMargin` and
`clampOffset`. In rpixi each `TilingSprite` computes a snapshot with its own `clamp_margin` and `clamp_offset`.
Set both fields on each view to share a setting. Whole images use the source's repeat sampler in both engines.
The test `tiling_offset_and_mip_bias_are_local_to_each_view` draws two views of one atlas frame.

## BGRA textures with WebGL2

- **Upstream:** `mapFormatToGlFormat.ts` uploads `bgra8unorm` as RGBA, so red and blue are swapped on WebGL only.
- **rpixi:** the renderer reorders the channels for WebGL2, and every backend shows the same colors.
- **Example:** the bytes 255, 0, 0, 255 are blue on WebGPU, but red on WebGL upstream.
- **Ported test:** none covers this. `other_formats_can_be_shown` in `crates/rpixi-render/tests/gpu/textures.rs` does.

## Textures that PixiJS cannot upload

- **Upstream:** these textures are black or transparent, because their upload fails:
  - with WebGPU, compressed formats that `blockDataMap` in `gpuUploadCompressedTextureResource.ts` does not know: BC4, BC5,
    BC6H, EAC, ETC2 without alpha, and those of BC and ETC2 with sRGB; also `r8unorm` and `rg8unorm` from DDS files
  - with WebGL, `r8unorm` and `rg8unorm` if a row is not a multiple of 4 bytes, and `rgb10a2unorm`
  - everywhere, compressed textures with another resolution than 1, whose size in pixels is counted twice
  - with WebGL, BC and ETC2 textures whose size is not a multiple of 4. WebGPU shows them distorted
- **rpixi:** draws all of them, with the same colors on every backend. Where one backend of PixiJS works, they are its
  colors. Blocks that go beyond the image are cut off, as PixiJS does for raw ASTC files.
- **Example:** a DDS file in `BC7_UNORM_SRGB` is black with WebGPU and correct with WebGL upstream.
- **Ported test:** none covers this. The tests in `crates/rpixi-render/tests/gpu/compressed.rs` and
  `crates/rpixi/tests/assets/compressed.rs` do.

## Preparing mixed resources and animated sprites

PixiJS 8.24.0 assigns `TextureSource.uid` and `GraphicsContext.uid` from separate counters.
`PrepareSystem` removes duplicates by number alone in `src/prepare/PrepareBase.ts`. When a texture
source and a graphics context have the same number, only the first stays in the upload queue.
rpixi keeps the first occurrence of each texture source, graphics context and view separately.

In `src/prepare/PrepareQueue.ts`, the check for `Sprite` also matches `AnimatedSprite`, so the queue
gets only the current frame's source. rpixi adds every frame of an animation registered with the
application, in order, then removes duplicate sources. For a separately managed animation, use
`Prepare::add_animation`.

See `sources_textures_drawings_and_children_in_tree_order`, `adjacent_sources_and_animated_frames_share_one_upload`
and `all_frames_are_uploaded_in_three_ticks` in `crates/rpixi/tests/app/prepare.rs`.

## Callbacks added during onRender

- **Upstream:** they run in the same frame or in the next one, depending on their render group, and removing one can
  skip another (`runOnRender` in `src/scene/container/RenderGroup.ts` walks over the list that changes).
- **rpixi:** they always run from the next frame on, and removing one skips no other. A running callback is not called
  recursively.
- **Example:** the callback of a node gives a callback to a sibling. Upstream runs it at once if both are in the same
  render group, but not before the next frame if the sibling is in a group that had its turn already.
- **Ported test:** none covers this. The contract tests in `crates/rpixi-core/src/interface/contract/callbacks.rs` do.

## Frames within onRender

- **Upstream:** the callback gets the renderer (`runOnRender` in `src/scene/container/RenderGroup.ts`), so it can draw
  any node in the middle of the frame, even the root of that frame.
- **rpixi:** the callback gets the scene and the time, but not the renderer. Calling `Scene::update` in it reports
  `FrameErrorKind::UpdateInCallback` and changes nothing, and the frame goes on. Handlers of events and of the ticker
  run between frames and can draw whatever they want.
- **Example:** a callback that draws a part of the scene into a texture has to become a callback of the ticker.
- **Ported test:** none covers this. The contract tests in `crates/rpixi-core/src/interface/contract/callbacks.rs` do.

## Listeners removed during an event

- **Upstream:** they still run for the current event if it is already at their node, because `_notifyListeners` in
  `src/events/EventBoundary.ts` goes on with the old list.
- **rpixi:** they do not, as in the DOM. A running handler is not called recursively.
- **Example:** a node has two listeners for `click`, and the first removes the second. Upstream runs both, rpixi only
  the first.
- **Ported test:** none covers this. The tests in `crates/rpixi/src/events` do.

## Stopping events that every node gets by itself

- **Upstream:** `pointerenter`, `pointerleave`, `pointerupoutside` and global movements go to one node after the other
  without `propagate`, and all share one event. If a listener calls `stopImmediatePropagation`, the nodes after it still
  get the event if they have one listener, but not if they have several (`_notifyListeners` in
  `src/events/EventBoundary.ts`). In the same way, a listener with `capture` at the target of any event cannot keep it
  from the other listeners there if there is only one.
- **rpixi:** stopping such an event ends it for the node of the listener, and has no effect on the others.
- **Example:** two nodes with two listeners each for `globalpointermove`. If the first listener stops the event,
  upstream runs one of the four, and rpixi three.
- **Ported test:** none covers this.

## Leaving nodes above the root

- **Upstream:** if the node that is drawn has parents, those get `pointerleave` and `mouseleave` when the pointer goes
  from there to where nothing is, although they never got `pointerenter` (`mapPointerMove` in
  `src/events/EventBoundary.ts`).
- **rpixi:** only the root and what is below it get events.
- **Example:** an application draws only a page of a book. Upstream tells the book that the pointer has left it.
- **Ported test:** none covers this.

## Releasing outside after the release was stopped

- **Upstream:** a listener that stops `pointerup` on its way down leaves the event in that phase. The nodes where the
  button was pressed then get `pointerupoutside` only if they listen with `capture` or have the property
  `onpointerupoutside` (`mapPointerUp` in `src/events/EventBoundary.ts`).
- **rpixi:** their ordinary listeners get it as well, as in all other cases.
- **Example:** the stage captures `pointerup` and stops it. A button that changed its texture at `pointerdown` and waits
  for `pointerupoutside` stays pressed upstream, but not in rpixi.
- **Ported test:** "should call a pointerupoutside property handler after a capture listener stops the pointerup" in
  `src/events/__tests__/EventBoundary.test.ts` is about the property, and passes.

## Browsers without pointer events

- **Upstream:** uses the events of the mouse and of touches instead, and `autoPreventDefault` only matters then
  (`src/events/EventSystem.ts`).
- **rpixi:** needs pointer events. All browsers with WebGL2 have them.
- **Example:** a page that deletes `window.PointerEvent` gets no events.
- **Ported test:** "should dispatch contextmenu when pointer events are not supported" in
  `src/events/__tests__/EventSystem.test.ts` is left out.

## Clicks in a closed shadow tree

- **Upstream:** compares the target element with the first node of `composedPath()`, as a listener of the window sees
  it. If the canvas is in a closed shadow tree, that is the host, so every release counts as one outside of the canvas,
  and there are never clicks (`_onPointerUp` in `src/events/EventSystem.ts`).
- **rpixi:** asks whether the canvas itself was told that this pointer is there, if the window finds the host.
- **Example:** a custom element with a closed shadow tree shows a button. Upstream sends `pointerdown` and
  `pointerupoutside`, rpixi sends `pointerdown`, `pointerup` and `pointertap`.
- **Ported test:** none covers this. The shadow tree in `src/events/__tests__/EventSystem.test.ts` is closed, but it
  only sees releases outside. `releases_are_told_apart_in_a_closed_shadow_tree` and the same for an open one in
  `crates/rpixi/tests/app/events/web.rs` do.

## Repeated movements of a resting pointer

- **Upstream:** `EventsTicker` repeats the last movement every 10 frames if there are dynamic nodes, in case one of them
  has moved below the pointer. It runs on `Ticker.system`, whatever the ticker of the application does.
- **rpixi:** it runs at the beginning of every update of the ticker of the application, and stops with it.
- **Example:** the ticker stands still, and an event moves a dynamic node below the pointer. Upstream sends
  `pointerover` within 10 frames, rpixi with the next movement.
- **Ported test:** none covers this. The tests in `crates/rpixi/tests/app/events/system.rs` do.

## Events without a page

- **Upstream:** a `FederatedEvent` has `nativeEvent`, `isTrusted`, `layer` and `offset`, and `EventBoundary` has the
  emitter `dispatch` and `addEventMapping`.
- **rpixi:** events are the same on the desktop, where the first two do not exist. `layer` and `offset` say nothing that
  `global` does not. Instead of `dispatch`, the root can listen with `capture`, and instead of `addEventMapping`, any
  event can be sent with `EventBoundary::dispatch_event`.
- **Example:** reading the files of a drop from `event.nativeEvent` needs a listener on the canvas of
  `Services::canvas`.
- **Ported test:** none covers this.

## Input from an element that is no canvas

- **Upstream:** `mapPositionToPoint` divides the `width` of the target element by its size on the page. After
  `setTargetElement` with an element without that property, such as a `div`, all positions are `NaN`
  (`src/events/EventSystem.ts`).
- **rpixi:** the element covers the whole screen, whatever it is.
- **Example:** a transparent `div` above the canvas takes the input. Upstream hits nothing.
- **Ported test:** none covers this. `another_element_can_take_the_input` in `crates/rpixi/tests/app/events/web.rs`
  does.

## Drawing after a new size

- **Upstream:** `resize` of the application draws the stage at once, and the ticker draws it again in the same frame. A
  size that was queued waits for an animation frame of its own (`src/app/ResizePlugin.ts`). The canvas has its new
  number of pixels at once, and is empty until something is drawn.
- **rpixi:** only draws at once if the ticker does not run. A queued size counts at the beginning of the next frame.
  While the ticker runs, the canvas keeps its pixels until the next picture, also after `Context::resize`.
- **Example:** `onRender` runs once per frame while somebody drags the border of the window, not twice. If a handler
  calls `Context::resize` and the canvas has no size in CSS, input counts at the wrong places until the next frame.
- **Ported test:** none covers this. Those for `resizeTo` in `src/app/__tests__/Application.test.ts` count the sizes,
  which are the same.

## After a lost device

- **Upstream:** opens a new WebGPU device once. If that fails, there is a warning on the console and nothing is drawn any
  more. Only systems of the renderer hear of a new device or context. A device that was passed in with the option `gpu`
  is not replaced (`src/rendering/renderers/gpu/GpuDeviceSystem.ts`). If the ticker stands still, the canvas stays
  empty. A container with `cacheAsTexture` is empty in any case, until `updateCacheTexture` is called.
- **rpixi:** does the same once, but tells the application with `Services::on_device`, which can try again with
  `Services::recover`. An application that shared its device opens one of its own. The stage is drawn once on the new
  device even if the ticker stands still. Cached groups are drawn again.
- **Example:** the driver restarts and is not ready at once. Upstream needs a new page, rpixi can try again a second
  later.
- **Ported test:** the cases about device loss in `src/rendering/renderers/gpu/__tests__/GpuDeviceSystem.test.ts` hold
  for both.

## One ticker for each application

- **Upstream:** `Ticker.shared` and `Ticker.system` exist beside the ticker of an application, and `new Ticker()` makes
  more of them (`src/ticker/Ticker.ts`). Drawing the stage is one of the callbacks that `count` counts.
- **rpixi:** only an application has a ticker, because its callbacks get the `Context` of that application.
  `Ticker::count` leaves out the drawing. A second speed or a pause of its own takes a factor in the callback. Another
  ticker can take its place, which ends the update that is going on. Upstream completes it.
- **Example:** animated sprites that upstream adds to `Ticker.shared` stop with the application in rpixi.
- **Ported test:** in `src/ticker/__tests__/Ticker.test.ts`, "should be available" is left out, and the cases that destroy
  a ticker end the application instead.

## Limits of the ticker

- **Upstream:** `minFPS` and `maxFPS` push each other. If rounding gets in between, their setters call each other until
  the stack overflows (`src/ticker/Ticker.ts`).
- **rpixi:** the second value counts for both.
- **Example:** `maxFPS = 20` and then `minFPS = 21` throws a `RangeError` upstream. In rpixi, both are 21.
- **Ported test:** none covers this. The tests in `crates/rpixi/tests/app/ticker.rs` do.

## Callbacks of the ticker that run once and remove themselves

- **Upstream:** such a callback is taken out of the list twice, and the one after it loses its place: once that one is
  removed as well, callbacks after it do not run any more (`emit` in `src/ticker/TickerListener.ts`).
- **rpixi:** nothing happens to the others.
- **Example:** `addOnce(a)`, `add(b)` and `add(c)`, where `a` calls `remove(a)`. If `b` is removed later, upstream calls
  `c` only once more.
- **Ported test:** none covers this. `a_callback_that_removes_itself_does_not_hide_the_next_one` in
  `crates/rpixi/tests/app/ticker.rs` is close to it.

## Depth of the scene

- **Upstream:** has no limit. Drawing about 5,100 nested containers overflows the stack of JavaScript.
- **rpixi:** at most 8,192 levels can be below a node, and at most 256 of them can be render groups, masks, nodes with
  a mask, or views other than sprites and graphics, because those need the stack. More returns `SceneError::TooDeep`
  and changes nothing.
- **Example:** a rope of 1,000 containers, each a child of the one before, works in both.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/frames.rs` do.

## Destroying a node

- **Upstream:** `destroy` only takes the children out of the node, unless it gets `{ children: true }`. The garbage
  collector finds those that nobody holds.
- **rpixi:** `Scene::destroy` also destroys everything below the node, because nobody else would.
  `Scene::destroy_keeping_children` does what `destroy` does in PixiJS.
- **Example:** a container with ten sprites leaves nothing behind.
- **Ported test:** the cases in `src/scene/container/__tests__/Container.test.ts` call the function that matches.

## Moving a node to another parent

- **Upstream:** `reparentChild` keeps the global transform of the last frame. If something has moved since then, the
  node jumps. Calling it for a node that is a child already throws.
- **rpixi:** keeps the present transform. A node that is a child already moves on top, as with `add_child`.
- **Example:** a new parent moves to x = 100 and gets a node before the next frame. The node stays where it is. In
  PixiJS, it moves by 100.
- **Ported test:** the cases for `reparentChild` in `src/scene/container/__tests__` stay the same. The tests in
  `crates/rpixi-core/tests/scene/children.rs` cover the rest.

## Replacing a node with itself

- **Upstream:** `parent.replaceChild(node, node)` removes the node.
- **rpixi:** changes nothing.
- **Example:** code that puts the same node back does not lose it.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/children.rs` do.

## Callbacks within cached groups

- **Upstream:** `onRender` does not run for render groups inside of a cached one that keeps its texture
  (`_updateRenderGroups` in `src/scene/container/RenderGroupSystem.ts`). It does run in the cached group itself.
- **rpixi:** runs in both.
- **Example:** a counter in such a group goes on.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/render_groups.rs` do.

## Values of the last frame

- **Upstream:** `getGlobalAlpha(true)` and `getGlobalTint(true)` combine the value of the render group in the last frame
  with the present one of the node, and leave out all parents in between (`getGlobalMixin.ts`).
- **rpixi:** `Scene::drawn_alpha`, `drawn_tint` and `drawn_transform` return what the node had in the last frame, or
  `None` if it was not drawn.
- **Example:** a node with the alpha 0.5 in a container with the alpha 0.5 has 0.25. Upstream returns 0.5.
- **Ported test:** the cases with `skipUpdate = true` in `getGlobalAlpha.test.ts`, `getGlobalTint.test.ts` and
  `getGlobalPosition.test.ts` expect these values.

## Tint and alpha from a former parent

- **Upstream:** if a render group ends, what was drawn in it keeps the tint and the alpha that it had there, until
  something sets them again (`updateColorBlendVisibility` in
  `src/scene/container/utils/updateRenderGroupTransforms.ts` only looks at nodes that are marked). So does a node that
  leaves its parent and is the root of a frame, but only if it is a view, such as a sprite. What is below a container is
  right.
- **rpixi:** every frame has the present values.
- **Example:** a container with the alpha 0.5 is a render group and contains a sprite. After `disableRenderGroup()`,
  the sprite still has the alpha 0.5. Upstream draws it with 1.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/random.rs` do.

## Rounding to pixels after the first frame

- **Upstream:** a sprite, a small `Graphics` or a small mesh keeps the `roundPixels` that it had when it was first drawn,
  because its element for the batcher only reads it then (`_initGPUSprite` in `src/scene/sprite/SpritePipe.ts`). What is
  not batched, such as a `Graphics` with many points, follows at once.
- **rpixi:** all of them follow in the next frame.
- **Example:** a sprite at x = 1.5 that was drawn before gets `roundPixels = true`. It moves to x = 2. Upstream draws it at
  1.5 for as long as it exists.
- **Ported test:** none covers this. `round_pixels_is_a_flag_of_the_node` in
  `crates/rpixi-core/tests/scene/properties.rs` does.

## Bounds of nothing

- **Upstream:** nodes without content have bounds from (0, 0) to (0, 0).
- **rpixi:** they are empty (`Bounds::is_empty`), so that they can be told from those of a point. Their `rectangle` is
  zero.
- **Example:** a container without children.
- **Ported test:** all cases that expect such bounds check both.

## Bounds of what its mask hides completely

- **Upstream:** if bounds and those of a mask have nothing in common, the result ends before it begins in one direction
  (`addBoundsMask` in `src/scene/container/bounds/Bounds.ts`). Others that are added to it get larger in the other one.
- **rpixi:** such bounds are empty and change nothing.
- **Example:** a cached group has a square that spans 0 to 24 on both axes, and another one from (-19, -28) to (5, -4)
  that is hidden by a mask on the right of it. Upstream makes the texture begin at y = -28, so that the upper edge of the
  first square is smoothed if the group is between two pixels. In rpixi, the texture ends there.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/bounds.rs` do.

## Render layers as masks or in other layers

- **Upstream:** a layer that is used as a mask or is attached to another layer also draws its nodes at its own place.
  The mask or the other layer draws them even if something around the layer is hidden (`collectRenderables` in
  `src/scene/layers/RenderLayer.ts` checks neither). Of what is in the same batch twice, such as a sprite, only the
  second can be seen, because `src/rendering/batcher/shared/Batcher.ts` remembers one place for each element. Render
  groups, large graphics and meshes with more than 100 vertices or an own shader are not batched, and masks, filters and
  everything that is not batched end a batch.
- **rpixi:** draws them only in the mask or in the other layer, and not if something around the layer is hidden, as for
  any other node.
- **Example:** a render group with the alpha 0.5 in a layer that is attached to another one looks as it does without
  layers. Upstream draws it twice, which hides 75 % of what is behind it.
- **Ported test:** none covers this, and no scene and no example of PixiJS uses layers in this way. The tests in
  `crates/rpixi-core/tests/scene/layers.rs` do.

## Nodes in the same layer as something above them

- **Upstream:** a layer draws such a node once for itself and once with the node above it (`collectRenderables` in
  `src/scene/container/container-mixins/collectRenderablesMixin.ts`). Of what is in the same batch twice, only the second
  can be seen, as in the section before. If the node contains another layer, that one is drawn twice as well, so that
  every level doubles the work.
- **rpixi:** draws each node once, at its own position in the layer.
- **Example:** a render group with the alpha 0.5 is in the layer of its parent, attached after it, and looks as it does
  without layers. Upstream draws it twice, which hides 75 % of what is behind it. If a child was attached before its
  parent, the parent covers the child. Upstream also draws the child on top of the parent, whether it is batched or not.
- **Ported test:** none covers this, and no scene and no example of PixiJS uses layers in this way. The tests in
  `crates/rpixi-core/tests/scene/layers.rs` do.

## Fast global bounds of hidden nodes in layers

- **Upstream:** `getFastGlobalBounds` counts a node in a layer that is not drawn because something around the node is
  hidden (`src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts`).
- **rpixi:** only what was drawn counts.
- **Example:** the bounds of a layer are empty if everything in it is hidden with its parents.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/layers.rs` do.

## Nodes of other render groups in layers

- **Upstream:** if a layer is in another render group than a node that it draws, the transform of the group of the layer
  applies to the node instead of that of its own group (`src/scene/layers/RenderLayer.ts`). `getFastGlobalBounds`
  counts the node there, too.
- **rpixi:** all nodes are at their own place, for the bounds and for filters around the layer as well.
- **Example:** a layer is in a render group at x = 100, and draws a sprite beside the group at x = 10. Upstream shows
  the sprite at x = 110.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/layers.rs` do.

## Stencil masks outside of a render group

- **Upstream:** if a node in a render group, or the group itself, has a mask outside of it, the transform of the group
  applies to the mask as well, because the mask is among the instructions of the group (`StencilMaskPipe.ts` in
  `src/rendering/mask/stencil`). Sprites as alpha masks are at the right place.
- **rpixi:** all masks are at their own place.
- **Example:** a render group at x = 100 has a `Graphics` beside it as its mask, which is at x = 100, too. Upstream
  masks at x = 200.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/masks.rs` do.

## Masks below a sprite that is a mask

- **Upstream:** they mask with nothing if they are no sprites themselves, because `AlphaMask` sets `renderable` of the
  sprite around them to `false` (`src/rendering/mask/alpha/AlphaMask.ts`).
- **rpixi:** they mask as anywhere else.
- **Example:** a sprite is the mask of one node, and a `Graphics` that is a child of the sprite is the mask of another
  one. Upstream hides the other node.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/masks.rs` do.

## Tint and alpha of views that are render groups

- **Upstream:** a view that is a render group itself is drawn with its tint and alpha twice.
- **rpixi:** applies them once.
- **Example:** a sprite with the alpha 0.5 and `isRenderGroup` looks like one without. Upstream draws it with 0.25.
- **Ported test:** none covers this. The scenes with such views have neither tint nor alpha.

## Tint and alpha within cached groups

- **Upstream:** a render group inside of one with `cacheAsTexture` gets the tint and the alpha of the outer one twice:
  from its own world color, and again when the texture is drawn (`_executeDirect` in
  `src/scene/container/RenderGroupPipe.ts`).
- **rpixi:** applies them once.
- **Example:** a render group inside of a cached container with the alpha 0.5 is drawn with 0.5. Upstream draws it with
  0.25, and the sprites beside it with 0.5.
- **Ported test:** none covers this. The scenes with groups in cached ones have neither tint nor alpha there.

## Rounding to pixels within cached groups

- **Upstream:** `roundPixels` rounds to parts of the whole texture, which is larger than what is cached in it
  (`uResolution` in `src/rendering/renderers/shared/renderTarget/GlobalUniformSystem.ts`). The steps are not pixels then.
- **rpixi:** rounds to pixels of the texture.
- **Example:** a cached group of 5 pixels is in a texture of 8. A sprite at x = 1 with `roundPixels` stays there. Upstream
  draws it at 1.25.
- **Ported test:** none covers this. No scene uses both.

## Masks without a parent

- **Upstream:** the own transform of a mask that has no parent does not count, because nobody updates it.
- **rpixi:** it does, relative to the render group of the node that uses the mask.
- **Example:** a mask at x = 100 without a parent cuts out what is there. Upstream masks at x = 0.
- **Ported test:** none covers this. In the scene `nested-container`, the only one with such a mask that has a position,
  both look the same.

## Sprites that are no masks any more

- **Upstream:** a sprite that was used as a mask stays hidden, because `AlphaMask` sets its `renderable` and does not
  set it back (`src/rendering/mask/alpha/AlphaMask.ts`). Other masks are drawn again.
- **rpixi:** all of them are drawn again.
- **Example:** `node.mask = sprite` and then `node.mask = null` leaves the sprite as it was.
- **Ported test:** none covers this. The only example that takes a mask away again does so with a `Graphics`.

## Masks and layers outside of what is drawn

- **Upstream:** if a frame draws only a part of the scene, masks and nodes in layers that are elsewhere in the scene
  still take part, with the state that they had when the whole scene was drawn.
- **rpixi:** both have to be below the root of the frame. Other nodes in a layer are not drawn, and other masks let
  nothing through.
- **Example:** drawing a container into a texture shows nothing if its mask is beside the container.
- **Ported test:** none covers this. No example of PixiJS that draws a part of its scene has such a mask or layer.

## Alpha masks that only touch the content

- **Upstream:** if a sprite and what it masks have an edge in common but no area, or if one of them has no area at all, the
  content is drawn without a mask, because filters without an area are left out (`src/filters/FilterSystem.ts`).
- **rpixi:** nothing of it is visible, as anywhere else outside of a mask.
- **Example:** a sprite at x = 0 that is 64 wide masks a `Graphics` from x = 64 to 128. Upstream shows all of the
  `Graphics`, and nothing of it if it begins at 65.
- **Ported test:** none covers this. `masks_that_miss_hide_everything` in `crates/rpixi-render/tests/gpu/masks.rs` does.

## Hidden sprites as masks

- **Upstream:** a sprite with `visible = false` has no bounds, which then count as a point at the origin of the screen.
  What it masks is drawn without a mask if its own bounds contain that point, and not at all otherwise.
  An alpha mask that is no sprite and draws nothing has the same effect.
- **rpixi:** draws it without a mask, wherever it is. Alpha masks that draw nothing hide everything.
- **Example:** content from x = 0 to 64 is visible with a hidden sprite as its mask. Moved to x = 16, it disappears with
  PixiJS and stays visible with rpixi.
- **Ported test:** none covers this. `masks_show_what_they_should` in `crates/rpixi-render/tests/gpu/random_masks.rs`
  does.

## Edges of drawn alpha masks

- **Upstream:** an alpha mask that is no sprite is drawn into a texture that begins at a whole number of units
  (`bounds.ceil()` in `src/rendering/mask/alpha/AlphaMaskPipe.ts`). If the resolution is no whole number, that can be
  between two pixels of the screen, and the edges of the mask get softer.
- **rpixi:** the texture begins at a whole pixel.
- **Example:** with a resolution of 1.25, a mask from x = 115 to 144 ends at the pixel 180. Upstream draws the last pixel
  before that with an alpha of about 0.75.
- **Ported test:** none covers this.

## Bounds of inverse masks

- **Upstream:** the bounds of something with an inverse mask are limited to the mask, which is where nothing of it is
  visible. Only the global bounds with alpha masks are right (`addBounds` and `addLocalBounds` in
  `src/rendering/mask/stencil/StencilMask.ts` and `src/rendering/mask/alpha/AlphaMask.ts`).
- **rpixi:** inverse masks do not limit bounds.
- **Example:** a square has a hole in its middle, made with an inverse mask. With a filter or `cacheAsTexture` around it,
  PixiJS shows nothing, because the texture only covers the hole. rpixi shows the square with its hole.
- **Ported test:** none covers this. `inverse_masks_do_not_limit_bounds` in `crates/rpixi-core/tests/scene/bounds.rs`
  does.

## Inverse stencil masks and other stencil masks

- **Upstream:** the stencil counts the masks around a pixel, and an inverse mask shows every pixel with another number
  than the one that it stands for. Within another mask, its content is also visible outside of that one. Within an
  inverse mask, other masks only show their content where the inverse one should hide it, and what follows after them
  is wrong as well (`src/rendering/mask/stencil/StencilMaskPipe.ts`).
- **rpixi:** shows what all masks let through, in any combination.
- **Example:** a container shows only its left half. In it, something has the upper half as an inverse mask. rpixi shows
  the lower left quarter, upstream all but the upper left one.
- **Ported test:** none covers this, and no scene of PixiJS combines them. `masks_can_be_nested` and the random scenes in
  `crates/rpixi-render/tests/gpu` do.

## Masks of stencil masks

- **Upstream:** a mask on something that is used as a stencil mask itself does not work. If it is a stencil mask, too, the
  outer mask is drawn with its colors, and what it should mask is missing. A sprite as the mask of a mask does nothing.
- **rpixi:** the inner mask cuts the outer one. In a stencil there is only inside and outside, so that sprites cut with
  their whole area there.
- **Example:** the mask of a picture is a white rectangle, and that has a circle as its mask. rpixi shows the picture in
  the common part. Upstream shows the white rectangle.
- **Ported test:** none covers this. `masks_can_have_masks` in `crates/rpixi-render/tests/gpu/masks.rs` does.

## Filters within stencil masks

- **Upstream:** if a child of a stencil mask has filters, all of their area masks, because the result is drawn into the
  stencil as a rectangle. Filters of the mask itself do nothing.
- **rpixi:** no filter within a stencil mask does anything. The shape below it masks.
- **Example:** a container with a circle that has an `AlphaFilter` masks like the circle. Upstream masks like the
  rectangle around the circle. It does the same with a circle in a container with the blend mode `difference`.
- **Ported test:** none covers this. `masks_apply_to_what_has_its_own_passes` in
  `crates/rpixi-render/tests/gpu/masks.rs` does.

## Texts as masks

- **Upstream:** a `Text` is a stencil mask, which shows what is inside of the rectangle around the whole text. With
  `BitmapText`, it is the rectangle around each letter.
- **rpixi:** the same, but both have a rectangle around each letter, because a `Text` also draws them one by one. With
  `MaskMethod::Alpha`, which PixiJS only has for sprites, the letters themselves are the mask.
- **Example:** "I I" in white is the mask of a red square. Upstream shows a red rectangle, rpixi one for each "I".
- **Ported test:** none covers this. `texts_can_be_masks` in `crates/rpixi-render/tests/gpu/text.rs` does.

## Color masks around other masks, filters and caches

- **Upstream:** a stencil mask within a color mask ends the color mask: its content and everything that follows changes
  all channels. With WebGL, an alpha mask there hides everything that follows. What gets a texture of its own, for a
  filter, a blend mode that reads the backdrop or `cacheAsTexture`, is drawn into that with the color mask, too. Without
  the channel for alpha, it is transparent there.
- **rpixi:** the color mask applies to all of its content when that is drawn into the target of the mask.
- **Example:** a container may only change red, and its first child has a `Graphics` as its mask. Upstream draws that child
  and the next ones in all colors. Another container may change green and blue and has a magenta child with
  `cacheAsTexture`. Upstream adds blue to what is behind it, and green stays.
- **Ported test:** none covers this. The tests whose names begin with `color_masks` in
  `crates/rpixi-render/tests/gpu/masks.rs` do.

## Scale mode of alpha masks on WebGPU

- **Upstream:** `mask.wgsl` in `src/filters/mask` reads the mask with the sampler of the content, which is a linear one.
  `mask.frag` for WebGL uses the scale mode of the texture of the mask.
- **rpixi:** uses the scale mode of the texture on every backend.
- **Example:** a sprite of 2 × 1 pixels with the scale mode `nearest`, a white pixel and a black one, is enlarged and
  masks a picture. rpixi shows the left half. Upstream lets it fade out to the right on WebGPU.
- **Ported test:** none covers this. `alpha_masks_keep_their_scale_mode` in `crates/rpixi-render/tests/gpu/masks.rs`
  does.

## Channels of color masks

- **Upstream:** `container.mask = 0b1000` stands for red with WebGL and for alpha with WebGPU, and the other bits are
  reversed as well (`GlColorMaskSystem.ts` and `PipelineSystem.ts` in `src/rendering/renderers`).
- **rpixi:** `Effects::color_mask` names red, green, blue and alpha in this order on every backend.
- **Example:** `color_mask: Some([true, false, false, false])` only changes red.
- **Ported test:** none covers this. `color_masks_and_masks_get_along` in `crates/rpixi-render/tests/gpu/masks.rs` does.

## Blend mode of a render group that is a view

- **Upstream:** if the blend mode of a view that is a render group changes, the view keeps the old one until something
  else asks for new instructions of the group.
- **rpixi:** the next frame has the new one.
- **Example:** `sprite.blendMode = 'add'` shows at once, whether the sprite is a render group or not.
- **Ported test:** none covers this. The tests in `crates/rpixi-core/tests/scene/render_groups.rs` do.

## Blend modes that read the backdrop

- **Upstream:** a view with a mode such as `difference` is drawn into a texture and blended as one picture. Its first
  child belongs to the same picture if it has the same mode, and so does the first child of that one. All other children
  get a picture of their own (`src/rendering/renderers/shared/blendModes/BlendModePipe.ts`, where `popBlendMode` uses the
  length of the name of the active mode as an index into its stack).
- **rpixi:** every view is a picture of its own, and so is a cached group. In a rotated render group, the area of such a
  picture is larger than upstream. That only shows where the backdrop is the content of a filter or a mask and
  translucent, because it counts twice in the whole area, as it does upstream.
- **Example:** a white sprite with `difference` and a white child above it. The child turns the inverted colors back.
  Upstream shows them inverted if it is the first child, and the original ones below the second child.
- **Ported test:** none covers this. `views_are_blended_one_after_the_other` in
  `crates/rpixi-render/tests/gpu/blends.rs` does.

## Edges of the backdrop

- **Upstream:** filters and blend modes that read the backdrop copy as many pixels as their area is long
  (`_copyBackTexture` in `src/filters/FilterSystem.ts`). Some read one more on the right and at the bottom: if the area is
  antialiased and ends between two pixels, or if the filter has a higher resolution than what is behind it and another
  filter follows. That pixel is transparent, or what an earlier use of the texture has left in it.
- **rpixi:** copies this pixel as well.
- **Example:** a container has a filter with the resolution 0.5 and antialiasing. In it, a black square with the mode
  `difference` spans x 5 to 15, which changes nothing. Upstream shows a darker line at its right edge, which also takes on
  colors of an earlier frame.
- **Ported test:** none covers this. `backdrops_do_not_read_what_others_left` in
  `crates/rpixi-render/tests/gpu/filters.rs` does.

## Filters within filters of another resolution

- **Upstream:** a filter only draws the visible part of its input. Its size is that of the root in pixels, divided by the
  resolution of the target around the filter, which can be the input of another filter or the texture of a cached group
  (`_calculateFilterBounds` in `src/filters/FilterSystem.ts`). With another resolution than that of the root, the result
  is not the visible part. In a cached group, it begins at the corner of the texture. Blend modes that read the backdrop
  are filters, too.
- **rpixi:** the visible part is the same for all filters, and all of the texture in a cached group.
- **Example:** on a screen of 32 × 32 with the resolution 1, a filter is around a container and has the resolution 2. A
  child with a filter of its own fills the screen. Upstream cuts the child off after 16 × 16, and it does the same in a
  container with `cacheAsTexture` and the resolution 2.
- **Ported test:** none covers this. `sharp_filters_do_not_cut_those_inside` in
  `crates/rpixi-render/tests/gpu/filters.rs` does.

## Filters in and around cached groups

- **Upstream:** `src/filters/FilterSystem.ts` leads what it measured in the coordinates of the world back into those of a
  cached group. If that is rotated, the area of a filter in it gets larger than the content. Masks in rotated render
  groups have the same effect on the filters around them. `DisplacementFilter` turns its directions with the whole
  transform of the sprite, and the texture of the group is turned again when it is drawn. If a cached group has a blend
  mode that reads the backdrop itself, the area begins at the origin of the group and not where its content begins. If it
  has an alpha mask and is not at the origin of the screen, it can disappear. So can what has an alpha mask that is no
  sprite in a cached group whose content does not begin at its origin.
- **rpixi:** everything in a cached group looks as if the group had no transform, and the group is blended where it is.
- **Example:** a cached group has a child from x = 20 to 52 and the mode `difference`. Upstream only shows the child up to
  x = 32. A `BlurFilter` with `repeatEdgePixels` in a cached group does not fade out at the edges. Upstream lets it fade
  out if the group is rotated.
- **Ported test:** none covers this. `cached_groups_are_blended_as_a_whole` in
  `crates/rpixi-render/tests/gpu/blends.rs` covers the blend mode.

## Cached groups and drawn alpha masks within filters

- **Upstream:** after the texture of a cached group, or of an alpha mask that is no sprite, drawing goes back to the
  target that was pushed last (`_executeCacheAsTexture` in `src/scene/container/RenderGroupPipe.ts` and
  `src/rendering/mask/alpha/AlphaMaskPipe.ts`). Filters and alpha masks do not push theirs, so that they have no effect on
  what follows in them.
- **rpixi:** they apply to all of their content.
- **Example:** a container with an `AlphaFilter` of 0.5 has a cached child and another one. rpixi draws both with 0.5,
  upstream draws them opaque.
- **Ported test:** none covers this. `filters_go_on_after_textures_of_others` in
  `crates/rpixi-render/tests/gpu/masks.rs` does.

## Filters around empty render groups and masked nothing

- **Upstream:** the empty bounds of a render group without content are infinite, and its transform makes them invalid
  (`src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts`). A filter around a rotated one is left out. An
  empty one with `cacheAsTexture` lets the content of the filter fill the screen. An empty container with a mask counts
  with the area of the mask.
- **rpixi:** neither groups without content nor masks of nothing count.
- **Example:** a container has a `ColorMatrixFilter`, something to show, and an empty container with `cacheAsTexture`.
- **Ported test:** none covers this.

## Resolution of cached groups

- **Upstream:** a group with `cacheAsTexture` keeps its texture if the renderer gets another resolution, until
  `updateCacheTexture` is called (`_updateCachedRenderGroups` in `src/scene/container/RenderGroupSystem.ts`).
- **rpixi:** draws it again, unless the options have a resolution of their own.
- **Example:** a cached text stays sharp if the window moves to a screen with more pixels.
- **Ported test:** none covers this. `caches_follow_the_resolution` in `crates/rpixi-render/tests/gpu/caches.rs` does.

## Noise on WebGL

- **Upstream:** the GLSL version of `NoiseFilter` (`src/filters/defaults/noise/noise.frag`) makes its random numbers out
  of the pixel, the WGSL version out of the place in the whole frame, from 0 to 1. So the same seed gives another pattern
  on each backend.
- **rpixi:** uses the formula of the WGSL version on every backend.
- **Example:** `new NoiseFilter({ noise: 0.5, seed: 0.25 })` looks alike everywhere, and a pixel gets another number in a
  frame of another size. Upstream shows something else on WebGL, where the size does not matter.
- **Ported test:** none covers this. `noise_follows_its_formula` in `crates/rpixi-render/tests/gpu/filters.rs` does.

## Zero in color matrices

- **Upstream:** `colorTone` and `night` of `ColorMatrixFilter` take 0 as if the argument was missing and use their default
  (`src/filters/defaults/color-matrix/ColorMatrixFilter.ts`).
- **rpixi:** 0 is 0, and there are no defaults.
- **Example:** `night(0, false)` makes everything black. Upstream gives the same as `night(0.1, false)`, and black as the
  dark color of `colorTone` gives a green one.
- **Ported test:** none covers this.

## Soft light on WebGPU

- **Upstream:** the WGSL version of `SoftLightBlend` (`src/advanced-blend-modes/SoftLightBlend.ts`) has the first two
  arguments of `select` the wrong way round, so dark colors get the formula for light ones and the other way round. The
  GLSL version is right.
- **rpixi:** uses the formula of the GLSL version on every backend.
- **Example:** 0.25 blended with 0.25 gives 0.156 on WebGL. Upstream gives 0.125 on WebGPU.
- **Ported test:** none covers this. The demo `container_blend-modes_comparison` shows it, and
  `node tests/demos/run.mjs patches` proves that nothing else differs.

## Drop shadows on WebGPU

- **Upstream:** a `UniformGroup` has one buffer, which is written at once (`updateUniformGroup` in
  `src/rendering/renderers/shared/shader/UboSystem.ts`), while all passes of a frame are submitted together. So every pass
  sees the last values. `KawaseBlurFilter` of pixi-filters 6.1.5, which blurs the shadow of `DropShadowFilter`, changes
  its uniforms before each pass and so blurs too little.
- **rpixi:** gives every pass uniforms of its own, so shadows look as they do on WebGL.
- **Example:** with the default blur of 2, the three passes sample at a distance of 2.5, 1.8 and 1.2 pixels. Upstream
  uses 1.2 for all of them on WebGPU.
- **Ported test:** none covers this. The demos with `wrong_on_webgpu = "shadow"` in `tests/demos.toml` show it, and
  `node tests/demos/run.mjs patches` proves that nothing else differs.

## Weight of texts on macOS

- **Upstream:** the browser draws the glyphs of `Text` and of `BitmapText` without a font file. On macOS, Chrome makes
  strokes thicker the brighter the color is.
- **rpixi:** draws them alike in every color, on every platform and a little thinner than Chrome draws black ones.
- **Example:** in the website demos, dark texts have 84 % to 89 % of the ink that Chrome uses. For bright ones it is
  78 % in the median and 61 % at the least. `tests/demos/README.md` explains how ink is measured.
- **White and other light texts** differ much more than black ones, above all small ones. This is the ink of rpixi compared
  to PixiJS, both with the font of the tests, on `#1099bb`:

  | | 8 px | 12 px | 16 px | 20 px | 24 px | 32 px |
  |---|---|---|---|---|---|---|
  | `Text` in white | 65 % | 70 % | 73 % | 76 % | 78 % | 78 % |
  | `BitmapText` in white | 90 % | 89 % | 90 % | 89 % | 90 % | 90 % |

  `Text` in black has 87 % to 88 % at 24 px. The color makes no difference for `BitmapText`, because PixiJS draws the
  glyphs in one color and tints them: at 26 px, it is 89 % in black, red and white. The scenes are
  `bitmap-text-dynamic-scaling`, `m4-text-alignment` and `bitmap-text-fill`.
- **Shadows and synthetic bold:** Chrome gives every shadow the weight of black letters. If a font has no bold face, it makes
  the letters bolder itself, but black ones by less: at 20 px, they have 79 % of the ink of white ones. rpixi treats all
  of them alike, so that such shadows have 119 % of the ink of Chrome at 20 px and 106 % at 40 px. The scene
  `m4-text-drop-shadow-low-res` shows it.
- **Ported test:** none covers this. The comparison of the demos gives all texts of PixiJS the glyphs of black ones, and
  lists for every text how much ink rpixi has compared to unchanged ones.

## Texts without a browser

- **Upstream:** the browser measures and draws texts (`src/scene/text/canvas/CanvasTextMetrics.ts`,
  `CanvasTextGenerator.ts`), with the fonts of the system and its own rules.
- **rpixi:** does both itself and only knows fonts that were loaded. A family that is not loaded, or only `sans-serif`
  and so on, falls back to the loaded ones in the order in which they were added. Without any font, a text is an error.
  In loaded fonts, lines and widths are those of Chrome, except that
  - full-width punctuation marks keep their width, while Chrome sets them closer to each other,
  - fonts that only have the old table `kern` are not kerned across hyphens, dashes, slashes and no-break spaces,
  - Apple's table `trak`, which some system fonts of macOS have, moves letters closer or apart. Chrome ignores it,
  - color glyphs are as wide as the font says. Chrome cuts their size off to 1/64 px, which makes them up to that much
    narrower. At other sizes, rounding can make them 0.0001 px wider, so that an emoji wraps that fills its line exactly,
  - the edges of bitmap emoji do not count for the width. Chrome measures up to 2 px more, and a quarter of an em more in
    italics,
  - tabs are spaces when the words of right-to-left text are put in order. In Chrome, those on both sides of a tab stay
    there,
  - two punctuation marks side by side in right-to-left text are kerned as in other text. Chrome does not do that,
  - Latin, Greek and Cyrillic letters are also kerned with each other, if the font has values for them. Chrome only kerns
    letters of the same alphabet,
  - some fonts, such as Arial, Times and Trebuchet, kern letters with spaces. Next to tabs and to other spaces than the
    ordinary one, such as no-break and full-width ones, rpixi and Chrome do not always do so at the same places,
  - Arabic vowel marks without a letter in front of them, such as after a space or a punctuation mark, or in another tag
    than their letter, can make a text wider or narrower. In `SplitText`, the last letter of an Arabic word is where it is
    in the whole word. Upstream adds up the widths of pairs, which can move it a little,
  - some fonts have other shapes for some languages (`locl`). Chrome goes by the `lang` of the page, or else by its own
    language. rpixi has no such setting, so letters have the shapes for other languages, and so do digits and "…" in the
    same word. Without letters, these have the default shapes. In Noto Sans TC, the "…" of "x…" is 0.06 em wider and lower
    than on a page in Chinese,
  - the height of a line comes from the letters of "|ÉqÅ" that the font has. Chrome takes those that it lacks from a font
    of the system, and lines get as high as these,
  - hyphens that the first font lacks (U+2010 and U+2011) come from the next one that has them. Chrome draws the "-" of the
    first font,
  - variable fonts only follow the weight and the size. Chrome also sets the axis `wdth` to 100, if a font has it. That
    only differs in fonts with another default,
  - with letter spacing, ligatures do not count. Upstream does not draw them either, but sets the letters as far apart as
    it measures with ligatures. That only differs in fonts whose ligatures are not as wide as their letters.
- **Examples:** at 26 px, 繁體中文，測試「標點」。 is 312 px wide. Upstream measures 299 px. A Latin "A" and a Cyrillic "Т" in
  Inter take 24.4 px at 20 px, and 26.2 px upstream. With a letter spacing of -1, "office" in Roboto Flex at 20 px and a
  weight of 550 is 45.7 px wide, and 44.8 px upstream. In a font of 100 px that only has capitals without accents, 70 px
  high, lines are 70 px high, and 105 px upstream on macOS.
- **Ported test:** none expects exact widths. `crates/rpixi-text/tests/pixi.rs` compares rpixi with a recording of PixiJS in
  Chrome, and `crates/rpixi-text/EVALUATION.md` has the results.

Known limit: the time for a very long line with right-to-left letters can grow with the square of its length. That happens
if the font changes at almost every character, and an opening bracket is never closed or only digits or accented letters
are in between. 100,000 such characters take up to 26 seconds. Most other lines of that length take 0.1 to 2 seconds.

## Right-to-left text with letter spacing or justified

- **Upstream:** `CanvasTextGenerator.ts` draws such texts letter by letter, or word by word, each to the right of the last.
  Hebrew and Arabic words read backwards with letter spacing, and Arabic letters do not join. In justified lines, the
  words are in the wrong order.
- **rpixi:** shapes and orders them as without letter spacing, and then adds the space.
- **Example:** "שלום" with `letterSpacing: 2` begins with "ש" on the left upstream, and on the right in rpixi.
- **Ported test:** none covers this. `crates/rpixi-text/tests/pixi.rs` compares the widths of such texts, which are the
  same, but not where their letters are.

## Parts of a text outside of its canvas

- **Upstream:** `Text` is drawn into a canvas of the measured size and `padding`. What reaches out of it is cut off, such
  as large shadows, or the lower half of a text with `textBaseline: 'top'`.
- **rpixi** keeps the entire drawing by default. Call `Text::set_clip_to_canvas(true)` to limit the visible
  glyphs or the finished picture to the canvas that PixiJS measures. Each side includes the padding and rounds
  up to whole logical units, then to whole pixels at the drawing resolution. Clipping affects the final quads
  and their texture coordinates. The layout and hit area stay the same, and `trim` still uses the entire ink
  for the size and placement of the text.
- **Example:** "Hg" with `textBaseline: 'top'` only shows its upper part upstream.
- **Filters in the style** get a picture that ends where the canvas does, as upstream, because some look at the edges. It is
  larger where letters or shadows reach out of the canvas. Optional clipping happens after the filter.
- **Tests** in `crates/rpixi-text/tests/text_view.rs` cover clipping at different resolutions, with and without
  trimming and with explicit anchors.

## Trimmed texts

- **Upstream:** `trim` cuts the canvas down to what is drawn, and `padding` is added again in pixels of the canvas, but taken
  away in units of the text (`src/scene/text/shared/AbstractTextSystem.ts`, `src/scene/text/utils/updateTextBounds.ts`).
  At another resolution than 1, this moves the text.
- **rpixi:** `padding` does not move trimmed texts. What is drawn goes as far as the blur of a shadow can reach, also where
  nothing is left of it after rounding, which is up to 2 px more on each side.
- **Example:** with `trim`, a padding of 6 and a resolution of 2, upstream draws a text 3 px further to the left and the top.
- **Ported test:** none covers this.

## Padding that ends between two pixels

- **Upstream:** `padding` moves the letters within the canvas, and the canvas back by as much. Chrome puts the letters on
  whole pixels of the canvas. If `padding` times the resolution is no whole number, these are between two pixels of the
  screen, so that the whole text is blurred.
- **rpixi:** `padding` does not move the letters. They stand on whole pixels of the screen and stay sharp.
- **Example:** with a padding of 5 and a resolution of 1.5, a text is up to 1 px higher or lower than upstream.
- **Ported test:** none covers this.

## Filters in the style of a text

- **Upstream:** the filters in `style.filters` go wrong in some cases (`src/scene/text/shared/AbstractTextSystem.ts`,
  `src/filters/FilterSystem.ts`):
  - If the resolution of the text is above 1, only its upper left part remains: half of the width and height with the
    resolution 2. `_calculateFilterBounds` divides a size in units by the resolution.
  - If all of them are disabled, the text is invisible, because `getTexture` takes its canvas away.
  - On WebGPU, several texts with canvases of the same size that change in the same frame all show the last one. The
    canvas of a text returns to the `TexturePool` before the commands that filter it are submitted, and the next text is
    uploaded into it.
  - `textureStyle` and `autoGenerateMipmaps` have no effect.
- **rpixi:** filters all of the text. Filters that are off change nothing, every text shows its own letters, and the
  texture has the style of the text.
- **Example:** two texts "H" and "I" with a `BlurFilter` in their styles and the same size show two times "I".
- **Ported test:** none covers this. `filters_of_a_style_are_there_from_the_first_picture_on` and
  `filters_of_texts_and_nodes_do_not_mix` in `crates/rpixi/tests/app/texts.rs` do.

## Splitting texts with collapsed spaces

- **Upstream:** `SplitText` counts the characters of the original text to find out where the measured lines end
  (`src/scene/text/utils/canvasTextSplit.ts`). If spaces or newlines were collapsed, or left out at the end of a line, it
  throws, loses the last characters or puts them into other lines.
- **rpixi:** splits the measured lines, so that every character is where it is in an ordinary text.
- **Example:** "a   b" with `wordWrap`. Upstream throws a `TypeError`.
- **Ported test:** none covers this. The tests in `crates/rpixi-text/tests/split.rs` do.

## Splitting a text again

- **Upstream:** the characters that are there are used again, one after the other. `SplitBitmapText` also takes one for
  every space and drops it (`src/scene/text-bitmap/utils/bitmapTextSplit.ts`). So with a new style, the scale or alpha
  that a character was given goes to another one, or is lost. `split()` leaves the former lines in the node, which are
  empty then.
- **rpixi:** every character keeps what it was given, in both kinds of text, and the former lines and words go away.
- **Example:** the "w" of "one two" in a `SplitBitmapText` has an alpha of 0.5. After a new font size, upstream shows
  the "t" like that.
- **Ported test:** none covers this. `characters_stay_the_same_nodes` and `nothing_is_left_behind` in
  `crates/rpixi-text/tests/split_text.rs` do.

## Newlines of two characters in bitmap text

- **Upstream:** `getBitmapTextLayout` divides the text into grapheme clusters, and `\r\n` is a single one that it does not
  take for a newline (`src/scene/text-bitmap/utils/getBitmapTextLayout.ts`). It is a space, or nothing if the font does
  not have it.
- **rpixi:** it ends the line, as `\n` does, and as both do in `Text`.
- **Example:** "a\r\nb" has one line upstream.
- **Ported test:** none covers this. `newlines_of_two_characters_end_lines` in `crates/rpixi-text/tests/bitmap_layout.rs`
  does.

## Kerning of large bitmap fonts

- **Upstream:** `DynamicBitmapFont` stores the kerning of a pair for both orders, if the widths are not exactly equal
  (`src/scene/text-bitmap/DynamicBitmapFont.ts`). At some sizes, the sum of two widths is off by a rounding error, which
  replaces the kerning of the pair in the other order.
- **rpixi:** ignores differences that are less than half of Chrome's unit of 1/65536 px, or not more than its own rounding
  errors, which are up to 1/2,500,000 em.
- **Example:** in a font of 400 px that was made from a variable one, "gÅ" is 2.3 % of an em wider upstream than in rpixi.
- **Ported test:** none covers this.

## Bitmap fonts that nobody uses any more

- **Upstream:** `BitmapFontManager` makes a font for the style of a bitmap text if none is installed under its name, and
  keeps it for good (`src/scene/text-bitmap/BitmapFontManager.ts`). Every other stroke, shadow or size of a text with a
  stroke needs another one. It warns when there are more than 50.
- **rpixi:** gives the same warning, but removes fonts that it made by itself when no text uses them any more, except for
  the last eight. Installed and loaded ones stay.
- **Example:** a text with a stroke whose size changes in every frame. Upstream needs at least 1 MB more for each size.
- **Ported test:** none covers this. `fonts_with_strokes_have_their_own_colors` in
  `crates/rpixi-text/tests/bitmap_text.rs` does.

## Bitmap fonts made of ideographs

- **Upstream:** `DynamicBitmapFont` measures the kerning between all characters that a font has
  (`src/scene/text-bitmap/DynamicBitmapFont.ts`), which takes longer the more there are.
- **rpixi:** leaves out pairs of two ideographs, which have none.
- **Example:** adding 200 Chinese characters takes 40,000 measurements upstream.
- **Ported test:** none covers this. `crates/rpixi-text/tests/pixi.rs` compares the kerning of other pairs.

## Bitmap fonts with large shadows

- **Upstream:** `DynamicBitmapFont` forgets the height of a row when it begins a page
  (`src/scene/text-bitmap/DynamicBitmapFont.ts`). If the next character is a blank for which the row has no room, the one
  after it is drawn over the first letter of the page, and both look like the two together.
- **rpixi:** every letter has a place of its own.
- **Example:** "字型 123" at 8 px with a shadow at a distance of 6.5 px. Upstream shows "型" and "1" on top of each other, at
  both places.
- **Ported test:** none covers this. `a_blank_does_not_hide_the_first_letter_of_a_page` in
  `crates/rpixi-text/tests/dynamic_font.rs` does.

## Blurred shadows in bitmap fonts

- **Upstream:** glyphs are not cut off at the edges of their place on a page, which has no room for the blur of a shadow.
  Blurred shadows of some letters reach into others, which then show a dark band at their edge.
- **rpixi:** draws each glyph into its own place only.
- **Example:** a text of 30 px whose shadow has a blur of 20.
- **Ported test:** none covers this. `glyphs_are_drawn_by_their_cells_only` in `crates/rpixi-text/tests/bitmap_text.rs`
  does.

## Bitmap fonts that are replaced or removed

- **Upstream:** a `BitmapText` only looks for its font when it changes itself. After `BitmapFont.install` with a name that is
  in use, old texts keep the old letters. After `BitmapFont.uninstall`, the next frame that shows one fails with
  `Cannot read properties of null`.
- **rpixi:** all texts use the fonts that there are in the next frame.
- **Example:** `BitmapFont.install` with the same name and another color changes existing texts only in rpixi.
- **Ported test:** none covers this. `installed_fonts_are_found_by_name_and_can_be_replaced` in
  `crates/rpixi-text/tests/bitmap_text.rs` does.

## Texts that look odd, as upstream

These are no deviations. They look like mistakes of PixiJS, but correcting them would make texts look different, so rpixi
does the same:

- **Kerning in bitmap fonts made from vector fonts** also applies to both letters in reverse order, unless a text that
  was set later needed that pair (`src/scene/text-bitmap/DynamicBitmapFont.ts`).
- **Gradients** ignore the alpha of their stops and of the fill, and radial ones also `scale` and `rotation`
  (`src/scene/text/canvas/utils/getCanvasFillStyle.ts`).
- **A newline at the end** of a tagged text adds no empty line, but does in other texts
  (`src/scene/text/canvas/utils/measureTaggedText.ts`).
- **Characters of a split tagged text** begin at the top of their line, so that different sizes have no common baseline
  (`src/scene/text/utils/canvasTextSplit.ts`).

## Loading before Assets.init is done

- **Upstream:** `Assets.init` in `src/assets/Assets.ts` marks the assets as initialized before it has loaded the manifest
  and tested the image formats. What is loaded until then finds neither names nor preferred formats.
- **rpixi:** loading, unloading and background loading wait for `Assets::init`. If the manifest cannot be loaded, the
  other options still count, and the error is logged as well as returned.
- **Example:** `init({ manifest: 'manifest.json' })` without `await`, then `load('hero')`. Upstream requests a file
  named `hero`, rpixi the one from the manifest.
- **Ported test:** none covers this. `everything_waits_for_the_initialization` in `crates/rpixi/tests/assets/facade.rs`
  does.

## Background loading after a failure

- **Upstream:** `_mapLoadToResolve` in `src/assets/Assets.ts` pauses background loading and only goes on after a success.
  After a failed call, it stops until another one succeeds.
- **rpixi:** goes on in both cases.
- **Example:** `backgroundLoad(['a.png'])`, then `load('missing.png')`. Upstream does not load `a.png`, rpixi does.
- **Ported test:** none covers this. `background_loading_continues_after_a_call_that_failed` in
  `crates/rpixi/tests/assets/facade.rs` does.

## Images unloaded while something that uses them is loading

- **Upstream:** the spritesheet or bitmap font is done with a destroyed texture, stays in the cache and is returned by
  every later call.
- **rpixi:** the call that was going on gets the same, but the asset is forgotten, so that the next one loads it again.
- **Example:** `unload('page0.png')` while the second part of a spritesheet is loading, then `load('sheet.json')`.
- **Ported test:** none covers this. `an_image_can_be_unloaded_while_its_sheet_is_loading` in
  `crates/rpixi/tests/assets/spritesheets.rs` and `a_page_can_be_unloaded_while_its_font_is_loading` in `fonts.rs` do.

## Assets on another platform

What follows from Rust, from the desktop or from the scope of rpixi. The tests are in `crates/rpixi/tests/assets`.

- **Results arrive in `Assets::update`.** Nobody but the application owns the texture library, so it has to be passed in,
  once per frame or with `Assets::complete`.
- **Errors have types.** Upstream passes on whatever was thrown. The wrong type of an asset is an error as well, and so are
  missing assets, unless the caller asks for an `Option`.
- **`AssetLimits`** refuse files and images that are too large, before there is memory for them.
- **The desktop reads files only.** Web addresses need `NativePlatform::mount`.
- **The desktop has no AVIF decoder.** Format detection chooses another file, if there is one.
- **WOFF and WOFF2** are decompressed by the crate `wuff` and not by the browser, so they need the feature `woff`.
  Known limit: a malicious WOFF2 file is refused, but until then it can take more than a thousand times its size in
  memory, at most about 1.8 GB. On the web that memory stays in use. An open change of `wuff` (number 29) limits it.
- **There are no settings for workers and `crossOrigin`,** and no loader for videos yet.

## Assets with fewer surprises

- **`Assets::reset`** cancels what is loading, frees all textures and fonts and empties all graphics contexts. Upstream
  only forgets them.
- **Graphics contexts of SVG files** are empty after they were unloaded, so whoever still shows one shows nothing. Upstream
  destroys them, and the next frame that shows one fails with `Cannot read properties of null`.
- **Spritesheets whose parts name each other** can be loaded at the same time. Upstream waits for ever.
- **Animations** leave out frames that the spritesheet does not have, with a warning. Upstream has `undefined` there.
- **Destroyed textures** are noticed in the next update or call. Upstream learns of them at once.
- **At most 4096 URLs** can be written as one with `{a,b}`. Upstream runs out of memory.
- **Text files are bitmap fonts** if their first line starts with `info` and they name a `face`. Upstream returns the text
  if another attribute comes before `face`.
- **Font families** that come from file names have no quotes, which are only for CSS.

## Files with compressed textures

The tests are in `crates/rpixi/tests/assets/compressed.rs` and `crates/rpixi/tests/assets/basis.rs`.

- **KTX:** PixiJS computes the size of ASTC textures with rounded numbers of bytes per pixel, so files with most other
  blocks than 4 x 4 are errors, or incomplete for 10 x 6. rpixi loads all of them. It also loads `GL_RGBA8`, the signed
  formats and `COMPRESSED_RG11_EAC`, which PixiJS takes for the signed format and refuses.
- **KTX2** is read without a worker and without `libktx`. PixiJS supports three formats besides Basis Universal, rpixi all
  those of BC, ETC2 and ASTC and the common ones without compression. With the `basis` feature, rpixi also accepts
  single 2D textures with one basic data format descriptor and explicit mip levels. These can use UASTC LDR
  with or without Zstandard supercompression, or ETC1S with BasisLZ. As with standalone Basis files, encoded channels
  retain their layout and the block and output limits below apply.
- **BasisLZ** uses the [KTX 2.0 global data layout](https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html).
  The loader accepts RGB or replicated red (RRR), optionally paired with AAA or GGG respectively. The second slice
  goes into the alpha channel in either case. Zero `bytesPlane` fields from older encoders are accepted. Levels must
  be contiguous after the global data, with each color slice immediately followed by its optional second slice.
  Extended data, video frames and other supercompression schemes such as Zlib are unsupported. KTX2 with BasisLZ
  has no per-slice checksum, so damage that leaves a valid stream may change the image without an error.
- **Zstandard** in KTX2 is supported for UASTC only. Each level must have one complete frame without a dictionary,
  with a window up to 8 MiB. The decoder checks the content checksum when present. The frame must expand to the
  exact UASTC size. For a level of N uncompressed bytes, the loader accepts up to N + floor(N / 8) + 256 bytes
  of input and ceil(N / 16384) + 16 Zstandard blocks. This bounds work even for empty blocks.
- **Standalone Basis Universal** files need the [`basis` feature](INTERFACES.md#the-application). The loader accepts a single 2D
  UASTC LDR or ETC1S image in version 0x13 with contiguous slices. It verifies the header, data and slice checksums.
  Y-flipped images, extended data, HDR and video are errors. The Rust decoder runs on the calling thread, yielding
  during checksums and transcoding. In addition to the asset limits, all levels together including edge padding must
  fit in 4,194,304 blocks and 256 MiB of output. As in PixiJS, the output uses unorm and defaults to straight alpha.
- **ETC1S** requires embedded endpoint and selector palettes. The loader accepts up to 16,384 entries per palette
  and 256 KiB each for the endpoints, selectors and entropy tables. Each color or alpha slice for N blocks can
  have up to 8 × N + 32 bytes. The predictor and selector runs cannot exceed the number of tiles or blocks left.
  The global and hybrid selector modes are unsupported.
- **ETC1S to ASTC** can encode colors differently from the PixiJS 8.24.0 transcoder. In a comparison on 30 synthetic
  images (10 with alpha, 124 mip levels), the encoded blocks differed in 74 levels. Across the 264,098 pixels
  inside the logical bounds, the largest absolute channel difference was 4 out of 255 and the mean was 0.518
  across RGBA. The mean over alpha alone was 0.008. These differences were measured by decoding the ASTC blocks
  on the CPU for both `.basis` and `.ktx2`. Differences may be larger for other images. BC7, ETC2 and RGBA8
  matched byte for byte.
- **Device checks** in `crates/rpixi/tests/assets/basis/etc1s.rs` draw a gray ETC1S image with alpha 157 on
  Metal, WebGPU and WebGL2. They exercise each supported compression family and the uncompressed fallback.
  After multiplying the captured RGB values by alpha, each channel must fall within one step of the expected
  premultiplied value. The additional straight RGB check allows two steps for both conversions together.
- **DDS:** mipmaps of textures with other sizes than 4 bytes per pixel have the right length. Both the original and DX10
  headers are checked for cube maps and 3D textures (dimension 4). Arrays and integer formats are also errors.
- **Premultiplied alpha:** DXT2, DXT4, the alpha mode of the DX10 header and the flag of KTX2 count. PixiJS takes every file
  for straight alpha, which makes translucent pixels of these too dark.
- **Damaged files** are errors with a reason. The declared size of each KTX level must fit in the file. KTX2 levels must
  follow the metadata and cannot overlap. PixiJS reads beyond levels, or reports a `RangeError`.
- **`TextureOptions`**, such as the scale mode, also work for these files. PixiJS only looks at `resolution`, and at `srgb` for
  ASTC.
- **BC formats with WebGL2** need all four extensions, `s3tc`, `s3tc_srgb`, `rgtc` and `bptc`, because wgpu knows them only
  together. Without one of them, PixiJS still uses the others, and rpixi uses another file or reports an error.
- **Another GPU** after a [lost device](INTERFACES.md#lost-devices) changes which files are preferred. Unloading an alias
  or a bundle releases the versions actually loaded through it, including those from the old GPU. PixiJS only checks
  preferences once.

sRGB formats are the same in both: the GPU converts the colors to linear ones and nothing converts them back, so that a
gray of 128 is drawn as 55.

## Colors of rare images on the desktop

On the web, Chrome decodes images. The desktop gives the same colors, up to rounding, except for these:

- **APNG files whose first image is no part of the animation:** the desktop shows that image, Chrome the first frame.
- **PNG with `cICP` for PQ, HLG, XYZ or a limited range:** the desktop does not know these.
- **PNG with a color profile for Lab, XYZ or an effect such as sepia:** the desktop ignores the profile.
- **PNG whose palette is too short:** missing colors are black on the desktop. Chrome repeats the last one.
- **Translucent pixels of images with `gAMA` or another color space than sRGB,** also on the web: Chrome multiplies by
  alpha before it converts colors for WebGL, and rpixi afterwards.
- **CMYK images with a color profile:** both interpolate the table of the profile, but not alike. This shows in strong
  cyan, by up to 25 of 255.

If WebGL is lost while images with premultiplied alpha are decoded on the web, they lose precision, because they are read
with a 2D canvas then.

## SVG files on the desktop

On the web, the browser draws SVG files for textures. The desktop does it with the crate `resvg`, which needs the
feature `svg` and supports less than browsers do. These differences are known:

- **Edges and thin lines** are smoothed in another way. In a detailed drawing, the means of blocks of 8 x 8 pixels differ
  from Chrome with the GPU by up to 14 of 255. Chrome without the GPU differs as much from it, and `resvg` is mostly
  between the two: outside by up to 5.6 in one block and by less than 1 on average. Where there are no edges, blocks
  differ by less than 2. `crates/rpixi/tests/compare-svg.mjs` measures this.
  For an SVG texture containing just one antialiased `circle`, the desktop can compute coverage directly from the
  distance to the circle. This keeps the edges of small circles smooth. It supports solid fills and solid, continuous
  strokes in either paint order, including fill and stroke opacity. The circle may be in groups and have a translation,
  rotation, reflection or uniform scale. Other documents, effects, nonuniform scales, subpixel radii or holes and
  coordinates too large for precise coverage use the regular `resvg` rasterizer.
- **Text** has the same layout, with the fonts of the system, but Chrome on macOS draws it bolder. If a file names no
  font that exists, or only `serif`, `sans-serif` and so on, it is the font that Chrome uses in English; in other
  languages Chrome has others. `system-ui` is not known. Emoji that consist of several characters, such as flags and
  families, and some symbols are drawn as boxes or in another font.
- **CSS:** only simple selectors work, not for example `:not()`, `:nth-child()` or `~`. Rules in `@media` and
  `@supports` are ignored, and so are `calc()`, animations, `d` and sizes such as the `width` of a `rect` in a style,
  `transform` with units, `clip-path` with a shape such as `circle()`, and a `background` of the whole file.
- **Variables of CSS** have one value in the whole file, the first one.
- **Colors** as `lab()`, `lch()` and `color-mix()`, those with `calc()`, and `color()` with another space than `srgb`,
  `srgb-linear` and `display-p3` are ignored, so that the color around them stays.
- **Other elements and attributes:** `foreignObject` is not drawn, `vector-effect="non-scaling-stroke"` and animations
  such as `animate` and `set` do nothing.
- **Embedded images:** color profiles and orientation are ignored, SVG files are not cut off at their edges, and nothing
  stands for images that cannot be read. SVG files without a size, or with other proportions than the `image` element,
  are scaled in another way. Images that are drawn at less than half of their size have rougher edges.
- **The last column and row of pixels:** if the size of the picture times the resolution has a fraction, what reaches
  beyond the picture covers them completely on the desktop, and only by that fraction in Chrome.
- **The size of the file** is another one if its `width` or `height` is written in a rare way: with `calc()`, with units
  such as `ch`, as a number that ends with a point, or with character references. The same goes for all sizes after a
  document type with a `>` in a comment.
- **Some files are errors,** while browsers draw at least a part: those that refer to themselves, that are nested very
  deeply, or that have shapes much larger than the picture. `AssetLimits` also count for embedded images, for patterns
  and for what filters change. Files with `<!ENTITY>` are errors if that makes them larger than 1 MB and more than five
  times as large as they are. Chrome only has a limit for entities in each other, but a lower one.
- **Files without the namespace of SVG** are drawn. For browsers they are errors.

Known limits: a small malicious file can take much time and memory. Drawing has a thread of its own and is an error after
10 seconds, but that thread cannot be stopped before it is done, and its memory cannot be limited. On an Apple M4 Pro, 20
masks in each other, each used twice, took longer than that and needed 3 GB until then, with a file of 3 KB. Markers on
3000 points of markers on 3000 points needed 7.5 GB, with a file of 12 KB.

## Mistakes in drawing instructions

- **Upstream:** some of them throw an exception, never end or lead to triangles without a place.
- **rpixi:** draws what can be drawn and goes on:

  | Instruction | Upstream | rpixi |
  |---|---|---|
  | `cut` after filling a path without a shape | `Cannot set properties of undefined` when drawing | no hole |
  | `arcToSvg` without a line before it | `Cannot read properties of null` when drawing | starts at the position of the last shape, as other lines do, or at the origin |
  | a circle with an infinite radius | never ends | nothing is drawn |
  | a number after `z` in path data, as in `M0 0L5 5z 5` | runs out of memory | the number is ignored |
  | an invalid color of a fill, stroke or texture | `Unable to convert color` | the default style, which is white, or the texture as it is, with a message in the log |
  | a color stop with an offset outside of 0 to 1 | `addColorStop` throws | the offset is used as it is, or the stop ignored if that is not finite |
  | shapes without a size in `buildGeometryFromPath` | vertices that are not numbers | the shape is left out |
  | a property without a value in the `style` attribute of SVG, as in `style="fill"` | `Cannot read properties of undefined` | the property is ignored |

- **Example:** `moveTo(5, 5).fill('red').rect(0, 0, 10, 10).cut()` has no shape that could get the hole.
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/tests/robustness.rs` does.

## Paths inside of paths

- **Upstream:** `addPath` copies the list of instructions, but not their numbers (`clone` in
  `src/scene/graphics/shared/path/GraphicsPath.ts`). `transform` changes the numbers, so it also moves the path that was
  added. A path inside of a path inside of another one is even moved again whenever they are divided into triangles.
- **rpixi:** the paths do not depend on each other after `add_path`.
- **Example:** a path with a line is added to another one, which is then moved by 10. Upstream also moves the line of
  the first path, and once more with every further transform.
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/path/tests.rs` does.

## Corners of arcTo that are nearly straight

- **Upstream:** `arcTo` draws a line instead of an arc if the cross product of both sides is less than 0.00000001
  (`src/scene/graphics/shared/buildCommands/buildArcTo.ts`).
- **rpixi:** does the same, and also if the sine of the angle between them is less than 0.000001. Coordinates have
  less precision here, and the rounding of a straight line could otherwise lead to a huge arc.
- **Example:** `moveTo(0, 0).arcTo(100, 0, 200, 0.00005, 100)` has a corner at (100, 0) instead of an arc with a
  length of 0.00005.
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/path/tests.rs` does.

## Holes that touch something

- **Upstream:** Earcut 3.0.2, which divides polygons, never ends for some of those whose holes touch or cross each
  other or the outline, or have the same point twice. It connects each hole with the outline and removes points that are
  in line with their neighbors, but goes on from the first one even if it was removed
  (`eliminateHole` in `src/earcut.js`). That stops the application.
- **rpixi:** has the same version of earcut and returns the same triangles, but notices that the way around a polygon
  does not lead back. Then this polygon is left out, with a message in the log.
- **Example:** the outline (0, 1), (1, 3), (0, 2), (2, 0), (3, 3) with the holes (1, 1), (3, 3) and (1, 2), (2, 2).
  About one of 45,000 random polygons with up to four holes and integers from 0 to 9 as coordinates is like that. None
  was found among several million whose holes touch nothing.
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/build/earcut/tests.rs` and
  `crates/rpixi-core/src/graphics/tests/robustness.rs` do.

## Order of holes that start with the same point twice

- **Upstream:** sorts holes with the same leftmost point by the direction of their first edge. A hole that has this
  point twice has no direction there, so the order depends on how the browser sorts (`compareXYSlope` in
  `src/earcut.js`).
- **rpixi:** sorts up to 63 holes like Chrome and Node.js. If there are more, holes without a direction come last.
- **Example:** 64 holes around (20, 20), one of which begins with (20, 20), (20, 20).
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/build/earcut/tests.rs` does.

## Batch mode after the first frame

- **Upstream:** `batchMode` and `customShader` of a `GraphicsContext` are only read when its shapes changed
  (`updateGpuContext` in `src/scene/graphics/shared/AbstractGraphicsContextSystem.ts`). Until then, a context that was
  drawn before stays batched or not batched.
- **rpixi:** both take effect in the next frame.
- **Example:** a context with one rectangle was drawn and gets `batchMode = 'no-batch'`. Upstream batches it until
  something is drawn into it.
- **Ported test:** none covers this. `batch_modes` in `crates/rpixi-core/src/graphics/tests/modes.rs` does.

## Graphics with a shader of their own

- **Upstream:** a `GraphicsContext` with a `customShader` is never batched, so each of its nodes is a draw call.
- **rpixi:** `GraphicsContext::set_material` takes a material of the batcher, and the drawing is batched with others that
  have the same one, whatever its size. Only dashed lines are still draw calls of their own.
- **Example:** 100 small drawings with the same shader are one draw call instead of 100.
- **Ported test:** none covers this. `batch_modes` in `crates/rpixi-core/src/graphics/tests/modes.rs` does.

## Dashed lines with textures

- **Upstream:** `DashLineShader` (`src/scene/graphics-smooth/shared/DashLineShader.ts`) builds its programs without
  `textured`, so they have no texture coordinates. A dashed stroke with a texture, a gradient or a pattern has a
  single color, that of one point of it.
- **rpixi:** the dashes show it like a stroke without dashes.
- **Example:** a dashed line of 100 pixels whose stroke is a gradient from red to blue. Upstream draws all dashes in the
  same color.
- **Ported test:** none covers this. `dashed_strokes_show_their_texture` in
  `crates/rpixi-render/tests/gpu/graphics.rs` does.

## Number of large Graphics on WebGPU

- **Upstream:** more than 2,046 drawings that are not batched in one call of `render` throw
  `UniformBufferBatch: ubo batch got too big`, because their uniforms share one buffer with a fixed size
  (`src/rendering/renderers/gpu/buffer/UboBatch.ts`). WebGL has no such limit.
- **rpixi:** the buffer grows.
- **Example:** 2,047 nodes that show a context with 1,000 circles.
- **Ported test:** none covers this. `many_large_graphics_are_drawn` in `crates/rpixi-render/tests/gpu/graphics.rs` does.

## Implicit starting points in exported SVG

PixiJS 8.24.0 in `src/scene/graphics/shared/svg/buildSVGPath.ts` can start a path with a line or a curve
without a move. For instance, exporting `lineTo(50, 0).lineTo(50, 50).lineTo(0, 50).fill(0)` gives
`L50 0L50 50L0 50`. SVG requires an initial move, so the path disappears when read back. A line after
`circle(20, 30, 5)` also starts at the left edge of the circle in SVG even though it starts at the center
in the drawing.

rpixi writes `M0 0` for the implicit origin and uses the drawing's shapes to find a continuation after
a closed shape. This can turn curves in that path into line segments. It rejects non-finite coordinates
before building shapes, including the radius in `roundRect(5, 5, 20, 20, NaN)`, for which PixiJS writes
`NaN` into the path. Export also returns an error if the document would exceed 128 MiB.

The upstream tests do not cover these inputs. The regressions in
`crates/rpixi-core/src/graphics/svg/export/tests.rs` check the path data, read the square back, and cover
the limits on numbers and output size.

## Limits of Graphics

- **Upstream:** the time and memory for a drawing are only limited by its numbers, so that a single one of them can
  stop the application.
- **rpixi:** has limits that drawings of a normal size do not reach:
  - Circles, ellipses, arcs and round joins have at most 4,096 segments. PixiJS uses more for circles with a radius
    above 99,000.
  - Stars and regular polygons have at most 16,384 points or sides.
  - Paths can contain each other 64 levels deep and have 4,194,304 instructions together with those inside of them.
    Others are left out, with a message in the log.
  - A path has at most about 8,388,608 points, and a drawing about 33,554,432 vertices. Smooth drawings have at most
    about 20,132,659 vertices, or 12,582,912 with a texture. What comes later is left out, with a message in the log.
  - Dividing all polygons of a drawing can take at most 4,294,967,296 steps along their edges. The polygon that reaches
    this and all later ones are left out, with a message in the log. With up to 300,000 points in a polygon, that takes
    about 40 seconds at most, or 50 in a browser. With millions of points in no order, every step takes longer, and all
    of them up to ten minutes. Rectangles, circles and other round shapes do not need these steps.
  - None of 58 large drawings that were compared reaches this limit, although PixiJS takes up to 50 seconds for one of
    them. The largest have 1,000,000 points without crossings, 200,000 points with 2,000 holes, or 98,000 points on a
    line that crosses itself at every scale. A polygon with 300,000 random points is left out.
  - Holes in path data are only searched until 8,589,934,592 pairs of points were compared, which takes about four
    seconds. Later ones are drawn as shapes. An outline with 200,000 points can have 700 holes with 60 points each.
  - An SVG document has at most about 8,388,608 points. After its first 1,024 radial gradients, others have textures
    with a width of 32 pixels.
  - Textures of gradients are at most 4,096 pixels wide.
- **Example:** a circle with a radius of 1,000,000 has 4,096 points at its edge instead of 13,012.
- **Ported test:** none covers this. `crates/rpixi-core/src/graphics/tests/robustness.rs`,
  `crates/rpixi-core/src/graphics/tests/large.rs`, `crates/rpixi-core/src/graphics/build/earcut/tests.rs`,
  `crates/rpixi-core/src/graphics/path/tests.rs` and `crates/rpixi-core/src/graphics/svg/tests.rs` do.

## Animated sprites

`src/scene/sprite-animated/AnimatedSprite.ts` in PixiJS 8.24.0 uses the signed remainder of a frame number to
find the time already played. When playing backwards with per-frame durations this can skip frames indefinitely.
With durations of 100, 200 and 300 ms, speed −1 and a step of 50 ms from frame 0, PixiJS alternates frames 2
and 1. rpixi counts from the beginning of each frame. It shows frame 2 for six steps, frame 1 for four and frame 0
for two. rpixi stores end times in thousandths of a tick and sums steps from
the last seek or wrap. This also corrects rounding at forward boundaries. For example, thirty single ticks reach
the end of a 500 ms frame exactly. PixiJS can still show the old texture for that tick.

PixiJS can also get stuck on a reverse step. With durations of 500, 500, 50 and 50 ms, start at frame 3, advance
by one tick at speed −0.5 and two at −1.25. Rounding leaves a full frame of time in a loop that adds more on every
iteration. rpixi skips whole cycles and looks up the new frame by binary search. It rejects empty sequences
and durations that fail to give strictly increasing finite end times with room for one more cycle before wrapping.
It ignores nonfinite time steps, including overflows in the conversion to thousandths of a tick.

For a sequence of three frames without looping, a jump by five frames from the beginning sets the current frame
to 2 in PixiJS but leaves texture 0 on screen. rpixi checks against the displayed frame and shows the last
texture before reporting completion. A callback can replace itself, seek or change sequences. Like event handlers,
a callback that is already running is skipped on nested calls.

See `crates/rpixi-core/src/objects/animated_sprite/tests.rs` for these cases.

## Spine skeletons

These compare `rpixi-spine` with the official runtime for PixiJS, `spine-pixi-v8` 4.3.17.

- **Alpha of render groups:** with two-color tinting, upstream leaves the alpha of a render group out of the dark color
  (`spine-ts/spine-pixi-v8/src/darktint/darkTintBit.ts`), so a skeleton that fades out as a render group leaves a glow.
  rpixi fades both colors. The test `tint_and_alpha_of_the_node_apply` in `crates/rpixi-spine/tests/gpu/two_color.rs`
  covers it.
- **Nodes in slots:** upstream overwrites the transform and alpha of the node at every update, and also its tint when
  `followSlotColor` is enabled. In rpixi, the node's own values apply on top of those of the slot. This lets the node
  keep its own color and move relative to its bone without another node around it.
- **Clipped nodes in slots:** if a clipping attachment starts while another one still has an effect, upstream ignores it for
  the meshes, but not for the nodes in the slots that follow (`updateAndSetPixiMask` in `src/Spine.ts`). rpixi ignores it
  for both. Inverse clipping attachments do not clip nodes at all, where upstream shows the wrong side.
- **First draw of a masked slot object** can differ when the upstream Spine pipe adds its mask after PixiJS has
  updated the transforms. The mask still has the identity transform while its parent has already moved. rpixi applies
  the parent transform immediately. The [comparison](../crates/rpixi-spine/compare/README.md) records both the original
  and the corrected upstream draw of that same pose and reports the original comparison separately.
- **Mipmaps:** an atlas can ask for the nearest mipmap with names like `MipMapLinearNearest`. Upstream always mixes two of
  them (`src/SpineTexture.ts`), rpixi follows the atlas.
