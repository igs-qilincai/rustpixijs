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
  `Scene::preload_view(node, resolution)` prepares just one view for a draw at the given resolution, without
  including its children or masks. It leaves the current frame and its resolution alone.
- **Batched uploads (M6a)** use `cx.prepare().add(root).add(texture).upload()`. The returned future holds no
  borrow of the context. Hand it to `cx.spawn` and keep ticking the application, with this content hidden until
  the future completes. `App::settled` pauses the ticker and cannot advance uploads.
  Each tick processes up to four distinct queue items by default. A drawing or text counts as one even when
  several textures belong to it. `queue()` shows the pending items and `dedupe()` keeps each first occurrence.
  Sprites and meshes using the built-in texture material share one item per source, even for separate draws.
  A mesh with a custom shader keeps its own view in the queue.
  Calling `upload()` deduplicates automatically. New additions join the current batch and all waiters finish
  together. A failed upload stops that batch. Cancelling it or destroying the application wakes the waiters.
  Sprites registered with `Services::animations` contribute every frame, including frames that have never been
  shown. Use `add_animation` for a manually managed animation. This corrects the unreachable AnimatedSprite
  branch after the Sprite check in PixiJS 8.24.0 `src/prepare/PrepareQueue.ts`.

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
  lines of graphics-smooth, whose attributes are partly positions and partly directions. Its shader reads textures with
  `sampleTextureImplicit` of `rpixi_render::shader::batch_prelude`, which is the fastest way on every backend. Only if it
  changes the texture coordinates so that their derivatives are wrong, it uses `sampleTexture` and gives others.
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
- **Texture coordinates** for meshes and tiled sprites come from `TextureMatrix::new(&texture, &textures)`.
  Its `map_coord` takes normalized coordinates of the original, untrimmed image into the source, including rotation.
  `multiply_uvs` applies it in place. The default margin is half a source pixel, or zero for original widths below
  ten logical units. `TextureMatrix::with_clamp` takes a margin and an offset in source pixels. Shaders use the
  normalized `u_clamp_frame` and `u_clamp_offset`. Obtain a new snapshot after frame, size, resolution or clamp changes.
  To retain an earlier margin across a resize, pass it explicitly. A missing source or zero trim width or height
  gives `None`. A negative trim dimension reverses the corresponding coordinate.
- **Destroyed textures** have no layout, but `TextureLibrary::last_size` still knows how large they were, so that what
  shows them can keep its size as in PixiJS. It remembers the last 4,096.
- **[Lost devices](#lost-devices):** the texture library keeps the pixels of all textures except those that only exist on
  the GPU. They are uploaded to a new device when it first draws them. Render targets have to be drawn again.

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
| 13 | Placing children | `PrepareContext::place_child` combines the child's own transform, tint, alpha and visibility with those of its placement. The placement tint defaults to white. |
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
| 9 | Shared fill and stroke types | `FillStyle`, `StrokeStyle`, which `rpixi-text` uses |
| 10 | Resolution, but not world scale | `ViewContext::resolution`, read in `validate` |
| 11 | Family, weight and style of fonts | Not part of these interfaces: `rpixi_text::FontDescriptor` exists, and the asset loader fills it |
| 12 | Count of rasterized glyphs | `Counters::glyph_rasterizations`, passed on to `RenderStats` |

What `rpixi-text` has for the nodes of line W3.5 (b). Every layout is kept by its node and updated, which reuses its
memory and does nothing if neither text, style nor font changed. Words that were not used lately have to be shaped, which
allocates:

| For | Call | With |
|---|---|---|
| Text | `prepare` | `TextLayout::update`. Returns `StyleChange`: nothing, only the paint, or the layout |
| | `bounds` | `TextLayout::width` and `height`, or `drawn_bounds` if the style has `trim` |
| | `validate` | `TextLayout::compositing` says whether the text has to be drawn into a section of its own: never, if the inherited alpha or blend mode requires it, or always |
| | `validate` | `TextLayout::draws(resolution)` lists every image in order: the key for the atlas, its place in whole pixels, whether it is fill, stroke or shadow, and the style with its color |
| | `validate` | `raster::rasterize` makes the image of a key that the atlas lacks. `GlyphImage::content` tells masks, which take the color, from color glyphs, which only take its alpha |
| | `validate` | `TextLayout::resolve_gradient` places a gradient for `GlyphDraw::line` and `span` |
| SplitText | after `update` returned a change | `TextSplit::update`. Each character is a text of its own with `TextSplit::char_style` |
| BitmapText | `prepare` | `BitmapTextLayout::update` with a `BitmapFace`, from a loaded `BitmapFontData` or a `DynamicBitmapFont` |
| | `bounds` | `BitmapTextLayout::bounds` and `origin` for an anchor |
| | `validate` | `BitmapTextLayout::draws`: page, frame and place in units of the font, to be scaled by `scale` from `origin` |
| | `validate` | `BitmapFace::screen_distance` for the shader of distance fields |
| Fonts of BitmapText | `prepare` | `DynamicFontKey` finds the font of a style. `DynamicBitmapFont::ensure_characters` returns a `GlyphCell` for each new glyph, whose `draws` are like those of a text, in pixels of the page |

`BitmapText` without a fill is white, other text black. Pages with distance fields must not be multiplied by alpha.

`rpixi_text::bitmap_text::BitmapText` is the view for bitmap texts. It looks for its font in `BitmapFontLibrary`, a shared
resource:

- **Loaded and installed fonts** are found by the names in `font_family`. Loading a font with `Assets`, or
  `BitmapFontLibrary::install`, adds them.
- **Other fonts** are made in `prepare` from the vector fonts of `FontLibrary`, one for all texts that look alike. Views
  count as their users until `removed`, and `maintain` frees the oldest ones without any, except for eight.
- **New characters** are added to the pages in `prepare`. Nothing that is there moves.
- **Distance fields** are drawn with `MaterialId::DISTANCE_FIELD`, which `rpixi-render/src/text` has.

`rpixi_text::text::Text` is the view for text in fonts loaded at run time. It uses two shared resources, `FontLibrary` and `GlyphAtlas`.
The application inserts both.

- **Glyphs** are drawn one by one from the pages of the atlas. Those of ordinary fonts are white there, so that a page
  serves every color. Pages have the format of sprites and the default material, so that texts, emoji and sprites are
  drawn together. Masks of one byte would take a quarter of the memory, but a material of their own.
- **Pictures.** Some texts are painted on the CPU into a picture in the atlas: always with gradients, textures, filters, blurred
  or transparent shadows, another texture style or mipmaps; with a stroke, a shadow or glyphs that cover each other only
  while the inherited alpha is below 1 or the blend mode is not `normal`. `EmitContext::begin_isolated` is not needed for that.
- **Fading** neither paints nor uploads anything. A picture is painted again if the text, a style that changes its look,
  or the resolution is another one, but not for a new alpha, tint, place or anchor.
- **Places** in the atlas only change in `maintain`, which then increases the version. Every text counts as a user of its
  images until `removed`.
- **Filters** in the style are applied once to the finished picture, which is as large as the canvas of PixiJS. The
  renderer does that, and neither knows the other: `GlyphAtlas::take_unfiltered` returns the pictures that were painted
  for a frame, each with an empty texture that the text already shows. Whoever draws the frame passes the picture through
  `WgpuRenderer::filter_texture` and the result through `rpixi_render::text::copy_texture`. `Context` does it
  between the update of the scene and drawing, so that the scene is not updated twice, and after a lost device for all of
  them with `GlyphAtlas::filter_again`. Later changes of a filter have no effect until the text changes, as in PixiJS.
- **Padding of filters:** `GlyphAtlas::set_filter_padding` says how much room a filter needs. The application knows that
  of `BlurFilter`. Others set `Filter::padding`, or the style has enough `padding`.

`rpixi_text::html_text::HtmlText` uses the same resources and the `text` feature on both platforms.
Pass markup and a `TextStyle` to `HtmlText::new`, then add the view with `Scene::create_view`.
The source stays available through `text()`. The last measured `layout()` exposes visible lines and
styled spans. Use `layout_html_text` to measure a string without a scene.

The parser recognizes `b`, `strong`, `i`, `em`, `u`, `s`, `br`, `p` and `span`. A span can specify
`color`, `font-family`, `font-size` in pixels, ems or percent, and `font-weight` in a quoted style
attribute. Other tags are ignored. Markup never enters a browser document. HTML text always paints
as one picture, including underlines and strike-through lines. The sampler and mipmaps follow the
view. `set_default_auto_generate_mipmaps` changes the default for new HTML texts on the thread.
Use `with_auto_generate_mipmaps` to override it for one view.

`rpixi_text::split_text::SplitText` and `SplitBitmapText` are no views, but own nodes: a container with one container for each
line, in these one for each word, and in these a `Text` or `BitmapText` for each character. `node`, `lines`, `words` and
`chars` return them, and they can be moved and faded like all others. What changes the text takes the `Scene`, because it
makes and destroys nodes.

Memory of the atlas:

- The first page has 512 × 512 pixels (1 MB), all others 1024 × 1024 (4 MB). Textures keep their pixels on the CPU, for
  lost devices, which takes the same again.
- Images with a side of more than 512 pixels get a texture of their own. No picture is larger than 8192 pixels on a side
  or 4096 × 4096 altogether. Larger texts are painted with a lower resolution.
- There is no limit for what texts in the scene use. Unused images are removed when they take more than 2 MB and more
  than those in use. Pages are merged when less than a quarter of them is used.
- Another 4 MB at most, on the CPU, are glyphs that are kept for painting pictures.

An interface in Chinese with 500 different characters in sizes of 14, 18 and 24 px, which are 1,500 glyphs:

| Resolution | Pages | On the GPU |
|---|---|---|
| 1 | 512² and one of 1024² | 5.2 MB |
| 2 | 512² and three of 1024² | 13.6 MB |
| 3 | 512² and five of 1024² | 22.0 MB |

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
- **Compressed textures** are textures with such a `TextureFormat`. Their pixels are rows of blocks, and the library only
  takes sizes of whole blocks, except for smaller mipmap levels. `RendererInfo::texture_compressions` says what the device
  supports. Textures in other formats are left out with a message in the log, like all that the GPU refuses. They always
  have straight or premultiplied alpha, and mipmaps only from the application. They cannot be targets or 3D textures.
- **Coordinates:** `CustomItem::transform` followed by `TargetInfo::projection` leads from the coordinates of a node to
  clip space. The first contains `RenderOptions::transform`, the second the offset of textures that only hold a part,
  such as the inputs of filters and the textures of cached groups.
- **Clearing in the middle of a frame**, like `renderer.clear` in a render container of PixiJS: `CustomPipe::draw` gets
  a `DrawPass`, which dereferences to the pass of wgpu. `DrawPass::clear` clears color, depth and stencil, each only if
  asked. `CustomPipe::clears` has to announce it, because everything drawn before has to be stored then. Pipelines and
  bind groups have to be set again afterwards.
- **The life of a pipe:** in every call that draws one of its instructions, a `CustomPipe` gets `begin`, `prepare` for
  each instruction, `flush`, `draw` for each instruction and `end`. Two of its methods are for freeing resources. They
  can do it at once, because all commands were submitted:
  - `end` comes after every call, also without an instruction for the pipe and after an error. That is the place to free
    what belongs to content that is gone, as graphics do with the drawings of contexts that nobody has any more.
  - `release_idle` follows it about every 30 seconds by default, for what was not used for `RendererOptions::max_idle_ms`.

  Calls that cannot begin, for example without a device or with an image that is too large, call nothing.
- **Pipes and lost devices:** if the device is lost during a call, that call still goes on to `end`. From then on, no
  call begins until there is a new device. `reset` comes before that, once or several times in a row, and also when the
  renderer is destroyed. A pipe then drops everything that it has from the device, such as handles, pipelines and bind
  groups, and keeps its settings. It is the same object afterwards, and the next `begin` may come with another device or backend.
- **Parts of a target:** the viewport is set when a pass begins. Scissors and copies have to add `TargetInfo::origin`.
- **Masks:** rectangles parallel to the edges become a scissor, other shapes are drawn into the stencil, and alpha masks
  are filters. The renderer sets the scissor and the stencil reference. Pipelines of pipes and filters have to take
  `TargetInfo::depth_stencil_state` and `TargetInfo::write_mask`, whose values belong into the key under which a pipeline is
  kept. Then whatever a pipe draws can also be a mask. The shapes of a mask are usually drawn twice, before and after what
  it masks, with other values each time.
- **Filters:** `FilterPass` has the backdrop, the area that the input covers and the size of the whole frame.
  `FilterPass::begin` takes care of clearing and of the masks around the filter.

The trait `Renderer` only has what an application needs from every renderer. Line (b) adds the following to its own
type:

- **Reading back** an existing texture. Like `capture`, it returns straight alpha. Textures with `AlphaMode::Straight`
  are not divided by alpha again.
- **Resizing** the window or canvas, with its resolution.
- **Textures of other GPU code** that are bound to a `TextureId` of the library.
- **What a whole frame costs:** `WgpuRenderer::stats` is about the last call, `WgpuRenderer::take_stats` about all since it
  was last asked.

### Meshes

`Mesh::new(mesh_geometry(&positions, &uvs, indices), texture)` takes local positions, normalized UVs and
optional `u32` indices. Add it with `Scene::create_view`. Its buffers are shared and observable. Replacing
the geometry through `Scene::view_mut` moves the subscriptions to the new buffers. The texture material
uses `TextureMatrix` for the current frame, including trim, rotation and source resolution.

`MeshBatchMode::Auto` batches ordinary textured triangles up to and including 100 vertices. `Batch` removes
the size limit and `NoBatch` keeps the vertices on the GPU. Depth testing, culling, instances and custom
shaders use the mesh pipe. `Mesh::start` and `Mesh::count` select the part to draw. The hit test follows the
selected triangles in local `aPosition` coordinates, before transforms introduced by vertex shaders or
instance attributes. Bounds use the whole position buffer. Both drawing paths skip invalid buffer
layouts. Use `BufferUsage::Vertex` for attributes and `BufferUsage::Index` for indices. A nonzero stride
must fit the attribute and be a multiple of four bytes within the WebGL2 limit of 255 bytes.

`Mesh::with_shader(geometry, shader)` matches the attributes and the shader resources by name. Supply the
textures on the shader. Each shader controls its own UV mapping. The declarations in
`GLOBAL_UNIFORMS_WGSL` and `LOCAL_UNIFORMS_WGSL` are optional. The mesh pipe supplies the projection in
group 0, the full node transform, premultiplied tint and alpha, and the pixel rounding flag in group 1.
Set `Mesh::straight_alpha` for a custom fragment shader returning straight colors. A texture material
reads the current alpha mode from the source on every draw.

Three generated meshes expose their common material and buffers through the `mesh` field.
Each is a view. Editing the existing buffers keeps the changes visible to every mesh that shares them.

- `MeshPlane::with_grid` builds two triangles per cell. The grid dimensions count vertices. With
  `auto_resize` enabled, the plane rebuilds its positions when the original logical size of its texture
  changes. A change to the UV mapping alone preserves deformations.
- `PerspectiveMesh::set_corners` projects a regular grid to four points in order from top left to top
  right, bottom right and bottom left. A singular projection leaves the earlier positions intact.
- `MeshRope` builds two vertices per point along a polyline. A positive `texture_scale` repeats the
  image according to the length of each segment and sets the shared source to repeat. At zero, each
  segment gets an equal part of the image. Set `auto_update` to false to group point edits and apply
  them with `refresh`. A change to the texture's logical height rebuilds the rope in either mode.

`plane_geometry`, `perspective_geometry` and `rope_geometry` build the same standalone geometry for
applications that control their own updates.

### Shaders and pipelines

- **Constants:** `Shader::overrides` replaces the values of `override` declarations in WGSL, for filters and meshes that
  come in several variants. Every set of values has its own pipeline, so they are not for what changes all the time.
  An unknown name or a value that is not finite is an error of the draw call.
- **Blend modes that read the backdrop:** `BlendMode::needs_backdrop` tells which. Nobody has to do anything for elements
  of batches. Every view with such a mode becomes a part of its own, which is drawn into a texture that is as large as the
  view and then blended by a filter. Custom instructions are treated alike. `CustomPipe::bounds` can tell how large they
  are, otherwise the texture is as large as the target. `filter::blend_filter` returns the filter of a mode for a node
  whose children have to be blended as one picture.
- **Filtered textures:** `WgpuRenderer::filter_texture` applies filters to a texture without a scene, like
  `generateFilteredTexture` of PixiJS. The result is a new texture of the same size, for the filters in the style of a
  text or for images that do not change.
- **Canvases with WebGL2** cannot be read. If a filter or blend mode needs the backdrop, the renderer draws into a texture
  and copies it into the canvas at the end of the call, like `useBackBuffer` of PixiJS but without being asked. With
  `auto_present` off, this goes on for the next images, because a later call may read what an earlier one draws. Only
  the image in which it is needed for the first time, by a call that does not clear, misses what was there.
- **Uniforms:** WebGL2 only takes uniform structs whose size is a multiple of 16 bytes. On every backend, the renderer
  makes the last member of other structs larger before it compiles a shader. Nothing moves, buffers that end with the
  last member are enough, and errors have the line of the original source. Numbers and vectors that are not in a struct
  cannot be made larger: uniforms such as `var<uniform> time: f32` are an error on every backend. WebGL2 also reads
  matrices with two rows (`mat2x2f`, `mat3x2f`, `mat4x2f`) from the wrong places. The renderer only warns about them,
  so use `vec4f` instead.
- **State:** `State::DEFAULT_2D` is `State.for2d()` of PixiJS, which writes no depth. `State::default()` is `new State()`,
  which does.
- **Targets:** `RenderTarget::texture(id)` is a whole texture, `RenderTarget::from(&texture)` the frame of one.
- **Textures of other code:** `bind_texture` and `unbind_texture` need the library that the id belongs to.

### Graphics

`rpixi-render/src/graphics` draws what `rpixi-core/src/graphics` prepares. Both belong to line (a) of W3.

- **Small drawings are batched**, with one element for each texture, all others get a draw call of their own. As in PixiJS,
  the limit is 400 coordinates of plain graphics or 400 vertices of smooth ones, and `BatchMode` overrides it.
- **`GraphicsDrawing`** is the payload for the pipe `GraphicsDrawing::PIPE`. It names its context with
  `WeakGraphicsContext`, and `revision` changes with the vertices. Everybody can write another pipe for it.
- **The copy on the GPU** belongs to the context. All nodes that show it, in any render group, use the same one. It is
  freed in the next frame after the context is gone, or if it was not drawn for `RendererOptions::max_idle_ms`.
- **What a frame costs:** nothing is divided into triangles or uploaded if nothing changed. Moving, tinting or fading a
  large drawing uploads its uniforms, at most 256 bytes each. Drawing into a context uploads its vertices and indices once,
  however many nodes show it. `graphics_that_stay_the_same_cost_nothing` and
  `graphics_drawn_again_keep_their_buffers` in `rpixi-render/tests/gpu/graphics.rs` check this.
- **Smooth lines:** the materials `SmoothGraphics::MATERIAL` and `SmoothGraphics::TEXTURED_MATERIAL` are always there.
  `GraphicsContext::set_dash_line` is the `DashLineShader` of PixiJS, whose lengths are read when drawing.
- **Own shaders** are materials of the batcher, set with `GraphicsContext::set_material`. They are used whatever the
  size and `BatchMode` are.
- **Textures that repeat:** filling or stroking with a texture switches its source to `WrapMode::Repeat` for good, as
  PixiJS does. Sprites with the same source repeat at their edges from then on.
- **Two random tests** compare changed drawings with new ones, `changed_graphics_look_like_new_ones` in
  `rpixi-core/tests/scene` and `random_graphics.rs` in `rpixi-render/tests/gpu`. `RPIXI_SEEDS=0..400` takes more scenes.

### Idle resources

The renderer checks for idle copies after submitting a frame. It uses `RendererOptions::clock` and checks every
30 seconds by default. With `WgpuRenderer::set_gc_frequency_ms(0.)` it checks after every call.
`set_gc_enabled(false)` suspends these checks, including those of custom pipes. Enabling starts a fresh interval.
`collect_garbage()` checks immediately even if the schedule is suspended. `set_max_idle_ms(None)` disables removal
by age but still lets scheduled pipe callbacks release resources whose owners are gone.

The default idle limit is 60 seconds. At that age, copies that can be rebuilt are released. Resources touched at
the current timestamp stay even if the limit is zero. The renderer keeps the content of render targets that exists
only on the GPU. `set_texture_auto_gc(&library, source, false)` keeps a source's copy in that renderer across idle
periods. Explicit unloads, deletion and device loss still invalidate it. The setting applies to new copies too.

Custom pipes can use `ResourceTable::collect_idle` on a table of their own. The renderer's shared tables also
contain resources owned by others, including render targets, and must never be swept by a pipe.
Collection invalidates each handle before calling
the pipe with the value, skips entries the callback removed, touched or protected with `set_auto_gc`, and leaves
new entries for a later call. Recursive collection of the same table does nothing. The separate `idle` and
`is_idle` queries still report ages strictly over the limit, regardless of protection.

## The application

`App` in `rpixi::app` owns a scene, a renderer and `Services`: ticker, assets, events, a texture pool, the background
color and tasks. It lends them as a `Context` to everything that runs between two updates of the scene:

| | Signature |
|---|---|
| Event handlers | `FnMut(&mut Context<'_>, &mut FederatedEvent)` |
| Callbacks of the ticker | `FnMut(&mut Context<'_>, &Tick)` |
| Ends of tasks | `FnOnce(&mut Context<'_>, T)` |
| Listeners for new sizes | `FnMut(&mut Context<'_>)` |
| Listeners for lost and new devices | `FnMut(&mut Context<'_>, &DeviceEvent)` |

These are final. `Context`, `Tick` and `Frame` can get more fields, and `Context` and `Services` more methods.
`Context::scene` and `Context::app` are separate, so both can be borrowed at once. `onRender` gets no `Context`, because
nothing can be drawn there.

A call of `App::frame` does this:

```text
Context::fit        if Services::queue_resize was called
Assets::update      adds what has arrived to the library and to the fonts
tasks               those that can go on, and their callbacks
Ticker              callbacks by priority, if it was started and time has passed
  first               looks again what is under a resting pointer, every 10 frames, if there are dynamic nodes
  HIGH                advance registered sprite animations, before callbacks at this priority
  LOW                 Scene::update of the stage, Renderer::render into the screen
  UTILITY             callbacks after drawing
present             once, if anything was drawn into the screen
```

- **Drawing at once:** `Context::render` takes any node and target. It updates the scene with that node as the root, the
  resolution of the target and a `delta_ms` of 0, and then draws. The node becomes a render group and `onRender` runs
  below it, as in PixiJS. Errors, counters and `needs_frame` of the update are in the report of the next frame.
  A frame always updates the stage again before it is drawn. `generate_texture` and `capture` work alike. Whoever draws
  without frames gets the report from `Services::take_report`.
- **Hidden nodes:** `Context::render` does nothing then, as in PixiJS. `generate_texture`, `capture` and `extract`
  return a picture of the right size that is transparent, whatever the clear color is. PixiJS creates a texture then,
  too, and neither draws nor clears it. `RenderError::Hidden` is only left for nodes that were deleted.
- **Pictures of nodes:** `Context::extract` is `extract.pixels` of PixiJS. It takes a node, whose local bounds decide
  what is in the picture, or a texture. `Context::extract_texture` is `extract.texture`. `extract_image` returns PNG
  bytes on the desktop and a decoded image element on the web. `extract_canvas` returns editable RGBA pixels on
  the desktop and a detached canvas on the web. `extract_base64` returns a PNG data URL. `extract_download` writes a
  new PNG file or asks the browser to download one. Each takes the picture at the call and returns a future that
  can go to `Context::spawn`.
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
  `Ticker::count` leaves out both built-in steps, animation and drawing.
- **Animated sprites** use a regular sprite node. `AnimationFrames::new` takes the textures of a spritesheet
  animation and `AnimationFrames::timed` takes textures with their durations in milliseconds. Both can be shared.
  `Context::animated_sprite` creates a node and registers its playback state in `Services::animations`. Attach the
  node to its parent as usual. A playing animation follows the application ticker while `auto_update` is enabled.
  The ticker drops the registration when it sees the node has been destroyed. To release it immediately, remove
  the animation and call `AnimatedSprite::destroy`. To step it yourself, use `AnimatedSprite::new` and `update`.
  The callbacks receive the sprite and scene. A loop callback runs before the texture changes, a frame change
  callback runs after the new texture and anchor are installed, and completion follows the last frame.
- **GIF files** use the default `gif` feature on both platforms. Load a file with
  `assets.load::<Rc<GifSource>>("example.gif")` or call `GifSource::from_bytes` with a texture library.
  All frames share the logical screen dimensions and have separate textures. `AssetLimits::image_pixels`
  covers their total pixel count. `TextureOptions` apply to every frame. The `fps` field of `AssetData`
  defaults to 30 and sets the delay before the first graphic control extension. A later frame without
  an extension inherits the previous delay, transparency index and disposal method. An explicit zero delay
  means 100 ms in PixiJS 8.24.0. Transparent pixels preserve the canvas underneath. Disposal 2 clears
  the whole canvas after that frame, even for a small patch. Disposal 3 restores the canvas as it was
  before the frame. Unload through `Assets` or release a source created from bytes with `GifSource::destroy`.
- **GIF playback** uses the timed `AnimatedSprite` clock. Call `Context::gif_sprite(source, options)` and
  attach the returned node, or play a `GifSprite` by hand. `GifSprite::new` starts playing immediately.
  Explicit `AnimatedSpriteOptions` default to paused, so set `auto_play` for automatic playback.
  Use `Services::animations.gif_mut(node)` to play, stop or seek. `Prepare::add(node)` includes all frames.
  `GifSprite::clone_in` starts a new node on frame zero, sharing frame textures and callbacks.
  On wrapping, GIFs report a frame change first and a single loop even if a tick spans several cycles.
  Remove a registered GIF with `Animations::remove_gif`, then call `GifSprite::destroy` to delete its node.
  Releasing the source invalidates all clones and the ticker drops their registrations on its next update.
- **Video frames** use the default `video` feature. `VideoSource::from_rgba` creates a texture from the
  first frame. Give `VideoSource::upload` the same texture library, the next width and height, and tightly
  packed straight-alpha RGBA8 bytes. Sprites holding `VideoSource::texture()` see each successful update,
  including changes in size. `VideoSource::destroy` releases the texture. Desktop programs supply their
  own decoded frames. Format preference for video files comes from `Platform::supports_video`, which
  defaults to false. On the web the browser's `canPlayType` selects MP4, M4V, WebM and Ogg video.
- **Web videos** can be loaded as either `Texture` or `Rc<VideoSource>` through `Assets`. The parser
  fetches a complete file within the asset limits and makes a temporary object URL for the video
  element. Unloading revokes the URL, cancels pending work and releases the frame texture.
  The application updates playing videos at HIGH priority. In `AssetData`, `autoPlay`, `autoUpdate`,
  `muted` and `playsinline` default to true. `loop` and `preload` default to false. Preloading waits
  for `canplaythrough`. `updateFPS` limits uploads, with zero allowing one per tick. For manual steps
  set `autoPlay` and `autoUpdate` to false. Await `source.seek(seconds)` before the frame.
  A seek waits for `seeked` if the time changed. During the frame, for example in a ticker callback,
  call `source.refresh(&mut scene.textures)` before drawing. To combine these two operations use
  `seek_and_refresh`.
  A WebGPU application's loader gives the renderer the video element. Refresh marks a new frame
  for the next draw, which copies it directly to the texture. Keep the video at the desired time
  until the draw. A second renderer can copy the same frame, including after garbage collection.
  On WebGL2 the browser converts the frame to RGBA via a 2D canvas. This conversion can give
  slightly different colors. Standalone assets and `VideoSource::from_element` also use that
  conversion. The caller owns an element passed to `from_element` and its URL. Await `load()` and
  refresh the texture manually. Loading and seeking default to a 30 second timeout, configurable
  with `preloadTimeoutMs`.
- **DOM overlays** are available on the web. Pass `DomContainer::from_element(element)` to
  `scene.create_view`, optionally with `.with_anchor(Point::splat(0.5))` to center the element.
  Screen draws through `App::frame`, `Context::render_stage` and `Context::render` place it above
  the HTML canvas. It receives ordinary browser input. Its local bounds use the element's layout
  size, which can be zero before the first draw. A resize observer follows layout changes even
  with the ticker stopped. The overlay is outside the canvas, including for filters and captures.
  `Services::dom_container_root()` returns its parent div. When drawing to an offscreen canvas, call
  `Services::set_dom_canvas(Some(canvas))` to use the position of an HTML canvas on the page.
- **Clearing:** `Services::clear_before_render` is `clearBeforeRender`, and says what `Services::screen_options` does.
  Without it, a frame starts out transparent and keeps what callbacks drew into the screen before the stage.
- **Another ticker** can replace `Services::ticker`. It advances animations and draws the stage. User callbacks
  stay with the old ticker. There is always one: `Ticker::stop` stands for `app.ticker = null`.
- **The screen:** `Context::resize` changes it and tells the texture pool. Then the stage has to be drawn, which the
  next frame does if the ticker runs, and `Context::render_stage` at once. `Services::on_resize` is the event `resize`.
- **What the size follows:** `AppOptions::resize_to` is `resizeTo`. `Context::fit` measures at once, like
  `app.resize()`, and `Services::queue_resize` and `cancel_resize` do the same as in PixiJS. On the web, the event
  `resize` of the window queues. A window of the desktop always decides about its size and resolution, and its changes
  count at once. The canvas gets its new number of pixels with the next picture, so that it is never empty in between.
  Only if the ticker stands still, it gets them at once and is empty until something is drawn, as in PixiJS.
- **The end:** `Services::exit` ends the loop after the callback. `App::destroy` and `WebApp::destroy` free the GPU, the
  listeners and waiting sizes, and `destroy_with_canvas` is `destroy({ removeView: true })`. After that, another
  application can use the same canvas. `App::destroy` returns the scene, in which the children of the stage are left
  unless `DestroyOptions::children` is set. On the desktop, `run` can be called again when it has returned.
- **Hidden windows:** there are no frames while a window is minimized or cannot be seen at all, and the ticker stands
  still. Tasks and assets go on. The first tick after that has the whole time in `elapsed_ms`, and `delta_ms` stays
  within its limit. This is what PixiJS does in a page that is in the background, because browsers stop animation frames
  there.
- **Fonts** are a resource of the scene, `rpixi_text::font::FontLibrary`, because text needs them in `View::prepare`.
  `Context::with_fonts` lends them. Their version changes with every face that is added or removed.
- **Assets** with a platform or parsers of one's own come with `AppOptions::assets`.
- **Files with compressed textures** are preferred to images if the device supports them, see below. The application tells
  the assets about every device with `Assets::set_texture_compressions`.

| | BC 1 to 7 | ETC2, EAC | ASTC | Without compression | Basis Universal |
|---|---|---|---|---|---|
| `.astc` | | | all 14 sizes of blocks, sRGB with `data.srgb` | | |
| `.dds` | all | | | 8 and 10 bits, floats | |
| `.ktx` | all | all | all | RGBA with 8 bits | |
| `.ktx2` | all | all | all | 8 and 10 bits, floats | UASTC LDR (raw or Zstd) and ETC1S (BasisLZ) with `basis` |
| `.basis` | BC7 | ETC2 RGBA8 | 4 x 4 | RGBA8 | UASTC LDR and ETC1S with `basis` |
| Metal | on Macs | with GPUs of Apple | with GPUs of Apple | yes | |
| WebGPU | `texture-compression-bc` | `texture-compression-etc2` | `texture-compression-astc` | yes | |
| WebGL2 | `s3tc`, `s3tc_srgb`, `rgtc` and `bptc` together | `etc` | `astc` | yes | |

On an Apple M4 Pro, Metal and Chrome 159 with WebGPU and WebGL2 support all of them. Most GPUs of PCs only have BC, and
most phones only ETC2 and ASTC.

- **Basis Universal** needs the optional feature `basis` of `rpixi`, off by default on desktop and Web. For example,
  add `features = ["basis"]` to the `rpixi` dependency in `Cargo.toml`. For a workspace build use
  `cargo build -p rpixi --features basis` and add `--target wasm32-unknown-unknown` for the browser.
  Both platforms use the same Rust codecs. Load a single 2D texture with
  `assets.load::<Texture>("image.basis")` or `assets.load::<Texture>("image.ktx2")`. The parsers are `loadBasis` and
  `loadKTX2`. The loader converts all Basis mipmap levels to
  BC7, ASTC 4 x 4, ETC2 RGBA8 or uncompressed RGBA8, in that order of preference. Set the device capabilities as above
  when using the loader outside an application. Pass `&[]` to `Assets::set_texture_compressions` to request the RGBA8
  fallback. Arrays, cube maps, video, HDR and external palettes are unsupported. See [limits and file types](DEVIATIONS.md#files-with-compressed-textures).
- **Tests and tools** that drive an application step by step can use `App::context` instead of `App::with`.
- **Without a GPU:** `App::with_renderer` takes `testing::TestRenderer`, which records what is drawn.

`run` and `WebApp` end if drawing fails, except because of a [lost device](#lost-devices).

## Accessibility

Set `AppOptions::accessibility` to `Some(AccessibilityOptions::default())` to install
accessibility for a canvas or window. The first Tab activates the tree. Mouse movement
deactivates it. These two behaviors can be changed independently, and
`enabled_by_default` starts with the tree active. Use `Services::accessibility.set_active`
to change it in a callback.

Assign metadata with `cx.app.accessibility.set(node, target)`. An `AccessibleTarget`
needs `accessible: true`. Its role defaults to `AccessRole::Button`. It can also be
a heading, link, image or group. The name comes from the hint, text or title, in that order.
Hiding a node or disabling its `children` hides the whole subtree. Positive tab indices
are visited first, then zeroes. Ties follow the scene order. Negative indices skip Tab.
Inspect `focus_order()` and `focused()` after drawing to the screen. Focus changes dispatch
mouse-over and mouse-out events. Activating a control dispatches click, pointer tap and tap.

On the web, the application mirrors the tree with HTML controls. Call `element(node)` after
a frame to inspect a control. The `debug` option shows the type, title and tab index.
The optional `touch_hook` is a focusable button for activating the tree with a touch reader.
Manual applications process input on `App::frame` or the next screen draw. A canvas attached
with `Services::set_dom_canvas` also receives the mirror. Detaching the canvas removes the
controls and listeners.

On the desktop, `run` attaches the AccessKit adapter before showing the window.
Custom window loops can queue Tab with `tab(reverse)` and get a complete AccessKit
`TreeUpdate` from `accesskit_tree(scale_factor)` after drawing.

## Events

`rpixi::events` has the events of PixiJS with the names of its types, such as `EventType::PointerDown`. This is the way
of an input:

```text
DOM event of the canvas        WindowEvent of winit
  app/web/input.rs               WindowInput::handle, WindowInput::send
                  \             /
               Context::send_event(&FederatedEvent)        features, position, cursor of the mouse
                         |
               EventBoundary::map_event                    hit test, over and out, clicks, global movements
                         |
               listeners of the nodes                      capture, target, bubble
```

- **Listeners:** the trait `SceneEvents` adds `on`, `on_with`, `off` and `replace_handler` to the scene, and
  `set_cursor` to its nodes. `eventMode`, `hitArea` and `interactiveChildren` are properties of the scene itself.
  Listeners go away together with their node.
- **The mode of nodes that were not given one** is `AppOptions::event_mode` or `Scene::set_default_event_mode`, the
  option `eventMode` of PixiJS. Changing it also counts for nodes that exist already, because PixiJS only looks it up
  when it needs the mode.
- **Changes while an event is on its way** are all allowed: adding and removing listeners, also the one that runs,
  moving and deleting nodes, drawing, and sending other events. The path of an event is fixed when it starts, as in the
  DOM, and nodes that are deleted in the meantime are left out. Listeners that are added at the node where the event is
  now do not get it any more, and those that are removed neither. A handler is never called again while it runs.
- **One event, several types:** as in PixiJS, `mousedown` and `pointerdown` are the same `FederatedEvent`, whose `kind`
  stays `PointerDown`. Click, tap and `pointertap` share a `Click`.
- **Positions** in `global` and `screen` are units of the screen, `client` and `page` those of the window. CSS sizes,
  scrolling and the resolution are taken into account. `Scene::to_local` is `getLocalPosition`.
- **Who gets the events:** the node that was last drawn into the screen with everything below it, like
  `lastObjectRendered`. Before the first frame, that is nobody.
- **Movements** in a page arrive as the browser sends them, which is at most once per frame. In a window, they wait for
  the next frame and become one, unless a button, key or finger comes in between. Wheels are not combined.
- **The mouse:** `events.cursor_styles` is `cursorStyles`, with values of `cursor` in CSS, CSS properties or callbacks.
  Windows load images in `url(…)` with the assets of the application.
- **Another element:** `Services::set_target_element` is `setTargetElement`. Its listeners are on that element then, and
  `None` removes them.
- **Input of one's own**, for example in tests, goes to `Context::send_event`. Scenes that the application does not draw
  itself, such as one shown in a texture, take an `EventBoundary` of their own.
- **`App` without a loop:** whoever runs one in a winit window of their own passes its events to `WindowInput`.

The cost of a movement depends on the number of interactive nodes, because the search looks at them one after the other.
It ends at the target unless somebody listens to global movements. `node crates/rpixi/tests/measure-events.mjs` compares
this with PixiJS. With 10,000 interactive nodes, it found these microseconds per movement on an Apple M4 Pro, as the
median of three runs on a computer that was not quite idle:

| Scene | PixiJS, Chrome | rpixi, Chrome | rpixi, desktop |
|---|---|---|---|
| All nodes on the stage | 642 | 108 | 65 |
| In 80 containers | 668 | 112 | 68 |
| The same, and each listens to `pointerover` and `pointerout` | 682 | 111 | 69 |
| The same, and each listens to `globalpointermove` instead | 713 | 589 | 338 |

The last row calls 10,000 listeners per movement, which takes about four fifths of the time there in rpixi. It varies the
most, from 332 to 372 on the desktop.

`node crates/rpixi/tests/record-events.mjs --check` lets PixiJS confirm the events that the tests expect.

## Lost devices

The GPU, its driver or the browser can take the device away at any time. An application goes on then and opens a new one
by itself, on the desktop as well as with WebGPU and WebGL2. `rpixi/src/app/device.rs` does this.

- **Until there is a new device**, callbacks of the ticker, tasks, events and sizes go on, and the scene is updated, but
  nothing is drawn. `App::frame` returns no error for that. Drawing with a `Context`, `generate_texture`, `capture` and
  `extract` return `RenderError::Lost` at once, and so do the captures that were not ready yet.
- **The application is told** by listeners of `Services::on_device`, which get the context and a `DeviceEvent`: `Lost`
  with the reason, `Failed` with the error, or `Restored`. `off_device` removes them. Without a listener, only the log
  says so.
- **With WebGPU and on the desktop,** the new device is opened right after `Lost`, and only once. After `Failed`, nothing
  happens until somebody calls `Services::recover`, which tries once more. A listener can do that, or show a message, or
  call `exit`. Chrome, for example, gives a page no device any more once its GPU process has crashed twice.
- **With WebGL2,** it waits for the event `webglcontextrestored` of the canvas, because every try before that would fail.
  `recover` does nothing in the meantime. Without the event, nothing is drawn any more, as in PixiJS.
- **Content that only existed on the GPU** is gone: textures that were drawn with `Context::render` or
  `generate_texture`, and those of other code. The application draws them again when it hears of `Restored`, which comes
  before the stage is drawn. Everything else comes back by itself, also cached groups.
- **If the ticker stands still,** the stage is drawn once on the new device, unless a listener has already drawn something
  into the screen.
- **The screen** is the same window or canvas as before. A window can only have one surface, so the old one is dropped
  before the new one is created. A canvas only ever has contexts of one type, so only the backend that it had before is
  tried. Whoever opens an `App` with a `Screen::Surface` has to call `Services::set_surface_source`, or the recovery
  fails. `run` and `WebApp` need nothing.
- **Shared devices:** every application that used the device opens one of its own.
- **Without an `App`:** `WgpuRenderer::lost` tells of the loss and `Gpu::watch` wakes a task because of it.
  `WgpuRenderer::reopen` starts over. It borrows the renderer until it is done, `start_reopening` and
  `finish_reopening` do not.
- **Renderers of one's own:** `AppRenderer` has `watch`, `open_device` and `use_device` for this. `TestRenderer::devices`
  loses the device of an application without a GPU, and lets opening a new one work, fail or wait.

On the desktop, wgpu only notices a loss while something is drawn or read back. If the ticker stands still, the window
shows its last picture until then. The first call that draws returns `RenderError::Lost`, and the stage is drawn as soon
as there is a new device.

On macOS, wgpu adds a layer to the window for every surface and never removes it. Each new device of an application in a
window therefore keeps the memory of about two images of that size until the window closes.

The tests are in `rpixi/tests/app/{device,canvas}.rs`, `rpixi-render/tests/gpu/{loss,layers,webgl}.rs` and, with a real
window, `rpixi/tests/window.rs`. `node crates/rpixi/tests/crash-gpu.mjs` ends the GPU process of Chrome under a running
application and looks whether its picture comes back.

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
application.

Lines (c) and (d) are done as well. Assets return an SVG file as a `Texture` or, with `parseAsGraphicsContext`, as a
`GraphicsContext` of line (c).

### Culling

Use `Scene::set_cullable(node, true)` to opt a node into viewport checks. Set
`AppOptions.culler` to `Some(CullerOptions::default())` to run these checks before
each stage update, including `Context::render_stage`. Automatic culling is off by
default. For another target, call `Scene::cull(root, viewport, skip_update_transform)`
before updating it. The viewport is in global coordinates.

The default culler uses the last frame's transforms, initially the identity,
including for nodes that were outside the viewport. To account for movement of a
node or its ancestors in this frame, set `CullerOptions.update_transform` to
`true` or pass `false` for `skip_update_transform`. A local `cull_area` moves with
the node. Without one, culling measures bounds and ignores filter padding.
When a mask clips these bounds, the mask subtree uses current transforms
even if the rest of the measurement uses the previous frame.

Culled nodes still contribute to bounds and hit testing. The culler stops at
culled or non-renderable parents, masks and nodes with `cullable_children` off.
Descendants skipped this way keep their flags. A node whose `cullable` option
is turned off loses its `culled` flag on the next visit. If automatic culling
is disabled entirely, use `Scene::set_culled` to clear existing flags manually.

### Properties of the scene

1. **One test changes scenes at random** and compares every frame with a new scene that has the same content:
   `a_changed_scene_shows_the_same_as_a_new_one`. It takes 300 scenes in every run. After changes of the scene, it has
   to pass with many more: `RPIXI_SEEDS=0..20000 cargo test --release -p rpixi-core --lib a_changed_scene`. A failure
   names the seed.
2. **Static scenes are not walked.** The cost of a frame depends on what changed, not on the number of nodes. In Chrome
   on an Apple M4 Pro, 100,000 sprites take 0.0 ms if nothing changed, 0.07 ms if 1 % moved, 3.5 ms if all moved and
   7 ms if 1 % was deleted and as many added. Another texture for 10,000 sprites takes 0.6 ms, or 0.9 ms if they
   keep their size. These are the times of the changes and of `Scene::update`. To measure them again, run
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

W3 added methods that do nothing unless somebody writes them:

- `View::default_label` is what `Scene::label` returns for a node without a label, and what `child_by_label` finds. It
  is the name of the class in PixiJS, such as `Sprite`, `SmoothGraphics`, `Text` or `Mesh`. Nodes without a view have none.
- `CustomPipe::end` and `CustomPipe::release_idle`, see [The renderer](#the-renderer).
