# Ports of the website demos

The demos of the PixiJS website, written with rpixi. `tests/demos` compares them with the originals: its
[README](../../tests/demos/README.md) has the rules and what a step is, and this one says how the code here works.

| Path | Purpose |
|---|---|
| `src/{content,objects,effects}` | One file for each demo of `tests/demos.toml`, named after its id. All of them exist |
| `src/common` | What several demos share |
| `src/demo.rs` | `Demo`, `Setup` and `DemoApp`, which are all that a demo needs besides rpixi |
| `src/player` | Runs a demo step by step: clock, timers, random numbers, input, copies, descriptions of texts |
| `src/web.rs`, `web` | The page that the harness opens |
| `src/desktop.rs` | The program that writes the pictures of the desktop |

## Local files for four demos

In addition to the [reference assets](../../tests/demos/README.md#setup), these demos load files from
`reference/rpixi-local/` at the repository root. Use material you have permission to use and keep it in this
ignored directory. The crate builds without these files. A missing file prevents the corresponding demo from
running on the platform shown below.

| Demo | File under `reference/rpixi-local/` | Platform |
|---|---|---|
| `mesh_shader-toy` | `mesh_shader_toy.wgsl` | All |
| `text_alignment` | `text_alignment.txt` | All |
| `text_split-text-tags` | `text_split-text-tags.txt` | All |
| `sprite_video_texture` | `video-picture-only.mp4` | Web |
| `sprite_video_texture` | `video-gpu/0000.rgba` through `video-gpu/0900.rgba` | Desktop |

For the shader, supply UTF-8 WGSL with a vertex entry point `vs_main` taking a `vec2f` position at location 0 and
a fragment entry point `fs_main` returning a `vec4f` at location 0. The demo prepends the global and local mesh
uniform declarations. Declare `shaderToyUniforms` at group 2, binding 0, with `iResolution` (`vec3f`) followed by
`iTime` (`f32`, in seconds).

For each text demo, save its paragraph as one UTF-8 line without a byte order mark, surrounding whitespace or a
final newline. The comparison depends on the original wording and spacing. Let `text_alignment` wrap the plain
paragraph at 480 px. In `text_split-text-tags`, mark the colored spans with `<mint>…</mint>`, `<rose>…</rose>`,
`<gold>…</gold>` and `<blue>…</blue>`. The demo wraps the tagged paragraph at 896 px.

For the video, copy just the H.264 video stream of the reference MP4 into a new MP4 without audio. Preserve the
color information, dimensions and timestamps. The 901 frames are 416 × 240 pixels, with presentation times
starting at zero and spaced 100/2997 seconds apart.

To prepare the desktop frames, seek the paused video in Chrome to `(i + 0.5) * 100 / 2997` seconds for each
zero-based frame `i`. Wait for `seeked`, then copy the video at its original size to an `rgba8unorm` WebGPU
texture with `copyExternalImageToTexture`. Read it back and strip row padding. Each file contains 240 rows of
416 opaque RGBA pixels, top to bottom, one byte per channel, with no header (399,360 bytes).

## Porting one

1. Read "Porting a demo" in `tests/demos/README.md`, and what `tests/demos.toml` says about the demo.
2. Replace the contents of its file, except for the id. `sprite_transform_rotation` shows everything that a demo usually
   needs. `rendering_render-group` has input, `misc_star-warp` a timer, and `rendering_render-texture_buffer` draws
   into textures.
3. Draw and compare. `pixi` is only needed once for a demo:

   ```sh
   node tests/demos/run.mjs pixi --demo <id>       # PixiJS, on WebGPU and WebGL2
   node tests/demos/run.mjs build                  # this crate for the browser
   node tests/demos/run.mjs rpixi --demo <id>      # R-GPU and R-GL
   cargo run -p demos -- --demo <id>               # R-N
   node tests/demos/run.mjs compare --demo <id>
   node tests/demos/run.mjs view                   # both sides next to each other
   ```

   `compare` notices pictures of another build, so all three cells have to be drawn again after a change. The command
   `ports` does everything between `pixi` and `view`, without `--demo` for all that are ported.
   `cargo test -p demos --lib --test registry` checks the player and demo list.
   `cargo test -p demos --test gsap` compares the shared animation code with values from GSAP.
   The filter tests draw offscreen, with `cargo test -p demos --test filters` on macOS and
   `node tests/visual/run.mjs test -p demos --test filters` for WebGPU and WebGL2.

## PixiJS and rpixi

[INTERFACES.md](../../docs/INTERFACES.md) describes the types of rpixi and the rules behind them. These tables are for
looking up what the demos use. Here, `cx` is the `Context` of the callback, `demo` the `DemoApp`, and `node` what
`cx.scene.create` has returned. Nodes only have a number: everything about them is asked of the scene. Nearly all calls
return a `Result`, whose `?` is left out.

### Nodes

In `rpixi_core::scene` and `rpixi_core::interface`; `Point` and `Matrix` are in `rpixi_core::math`, and `Color` is in
`rpixi_core::color`.

| PixiJS | rpixi |
|---|---|
| `new Container()` | `cx.scene.create(NodeKind::Container)` |
| `new Sprite(texture)` | `cx.scene.create(Sprite::new(texture))` |
| `AnimatedSprite.fromFrames(names)` | `cx.animated_sprite(cx.app.assets.animation_frames(names)?, Default::default())` creates and registers the sprite at high priority |
| `animated.play()` | `if let Some(sprite) = cx.app.animations.get_mut(node) { sprite.play() }` |
| `sprite.anchor.set(0.5)` | `sprite.set_anchor(Point::splat(0.5))` before `create`, or as in the next row |
| `sprite.texture = texture` | `if let Some(sprite) = cx.scene.view_mut::<Sprite>(node) { sprite.set_texture(texture) }` |
| `parent.addChild(node)`, `addChildAt(node, 0)` | `cx.scene.add_child(parent, node)`, `add_child_at(parent, node, 0)` |
| `parent.removeChild(node)`, `parent.children` | `cx.scene.detach(node)`, `cx.scene.children(parent)` |
| `node.destroy()`, `node.destroy({ children: true })` | `cx.scene.destroy_keeping_children(node)`, `destroy(node)` |
| `node.x = x; node.y = y` | `cx.scene.set_position(node, [x, y])`. There is nothing for one of them alone |
| `node.scale.set(2)` | `cx.scene.set_scale(node, Point::splat(2.0))` |
| `rotation`, `angle`, `skew`, `pivot`, `origin`, `alpha`, `visible`, `renderable`, `label` | `cx.scene.set_rotation(node, …)` and `cx.scene.rotation(node)`, and so on |
| `node.zIndex = 1`, `parent.sortableChildren = true` | `cx.scene.set_z_index(node, 1.0)`, `set_sortable_children(parent, true)` |
| `node.tint = 0xff8000`, `node.tint = 'red'` | `cx.scene.set_tint(node, [0xff, 0x80, 0x00])`, `set_tint(node, Color::new("red")?.to_uint8_rgb_array())` |
| `node.blendMode = 'add'` | `cx.scene.set_blend(node, BlendMode::Add)` |
| `node.width = 100`, `node.height = 50` | `cx.scene.set_width(node, 100.0)`, `set_height(node, 50.0)`. Sprites keep this size with another texture |
| `node.setSize(100, 50)` | `cx.scene.set_size(node, [100.0, 50.0])`. As in PixiJS, another texture changes the size again |
| `node.width`, `node.height` | `cx.scene.width(node)`, `height(node)`, or `size(node)` for both |
| `node.getLocalBounds()`, `node.getBounds()` | `cx.scene.local_bounds(node)?.rectangle()`, `global_bounds(node)?.rectangle()` |
| `node.toGlobal(point)`, `node.toLocal(point, from)` | `cx.scene.to_global(node, point)`, `to_local(node, point, Some(from))` |
| `new Container({ isRenderGroup: true })` | `cx.scene.set_render_group(node, true)` |
| `node.cacheAsTexture(true)`, `node.updateCacheTexture()` | `cx.scene.set_cache(node, Some(CacheOptions::default()))`, `update_cache(node)` |
| `new RenderLayer()`, `layer.attach(node)` | `cx.scene.create(RenderLayer::new())`, `cx.scene.attach_to_layer(layer, node)` |
| `node.onRender = callback` | `cx.scene.set_on_render(node, Some(Box::new(callback)))`. It gets the scene, but no `Context` |

### Textures and drawing

`GenerateTextureOptions` is in `rpixi_render`, everything else in `rpixi_core::interface`.

| PixiJS | rpixi |
|---|---|
| `RenderTexture.create({ width, height })` | `cx.scene.textures.create_target(TextureDescriptor::new(width, height))`. The result is a `TextureId`, which `Sprite::new` takes, too |
| The same with `resolution: 2` | `TextureDescriptor { resolution: 2.0, ..TextureDescriptor::new(2 * width, 2 * height) }`, because the size is in pixels here |
| `antialias`, `scaleMode` of a texture | Fields `antialias` and `style` of the descriptor |
| `renderer.render({ container, target })` | `cx.render(node, &RenderOptions { target: RenderTarget::texture(id), ..RenderOptions::default() })`, which clears the texture first |
| `clear: false`, `clearColor`, `transform` | Fields `clear: None`, `clear: Some([r, g, b, a])` and `transform: Some(matrix)` of these options |
| `renderer.render(app.stage)` | Nothing, the application draws the stage |
| `renderer.generateTexture(node)` | `cx.generate_texture(node, &GenerateTextureOptions::new(region))` with `let region = cx.scene.local_bounds(node)?.rectangle()` |
| `frame`, `resolution`, `antialias`, `clearColor` | `region`, and fields `resolution`, `antialias` and `clear` of these options |
| `new Texture({ source, frame })` | `Texture::new(texture.source(), TextureFrame { frame: Some(rectangle), ..TextureFrame::default() })` |
| `texture.width` | `cx.scene.textures.layout(&texture)`, whose `orig` has the size |
| `texture.source.scaleMode = 'nearest'` | `cx.scene.textures.set_style(texture.source(), SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest))` |

### Assets

In `rpixi::assets`. Everything here returns at once. The value comes with `demo.wait_for(cx, loading, callback)`, which
stands for `await`.

| PixiJS | rpixi |
|---|---|
| `Assets.load(url)` | `cx.app.assets.load::<Texture>(url)`. Others are `GraphicsContext`, `Rc<Spritesheet>`, `Rc<BitmapFont>`, `Rc<serde_json::Value>` |
| `Assets.load([first, second])` | `cx.app.assets.load_all([first, second], LoadOptions::default())`, and then `loaded.get::<Texture>(first)` |
| `Assets.load(url, onProgress)` | `cx.app.assets.load_with::<Texture>(url, LoadOptions::on_progress(callback))` |
| `Assets.load({ alias, src, data: { resolution: 4 } })` | `cx.app.assets.load::<Texture>(UnresolvedAsset::new(src).with_alias(alias).with_data(AssetData::new().with("resolution", 4)))` |
| Other keys of `data` | The same names: `scaleMode`, `alphaMode`, `autoGenerateMipmaps`, and for SVG `width`, `height` and `parseAsGraphicsContext`, which needs `load::<GraphicsContext>` |
| `Assets.add({ alias, src })`, `Assets.get(alias)` | `cx.app.assets.add(UnresolvedAsset::new(src).with_alias(alias))`, `cx.app.assets.get::<Texture>(alias)` |
| `Assets.init({ manifest })` | `cx.app.assets.init(AssetsOptions { manifest: Some(url.into()), ..AssetsOptions::default() })` |
| `Assets.loadBundle(name)`, `Assets.backgroundLoad(urls)` | `cx.app.assets.load_bundle(name, LoadOptions::default())`, `background_load(urls)` |

### Time and events

Priorities are in `rpixi::app`, events in `rpixi::events`, `EventMode` and `HitArea` in `rpixi_core::interface`.

| PixiJS | rpixi |
|---|---|
| `app.stage`, `app.screen`, `Math.random()` | `demo.stage()`, `demo.screen()`, `demo.random()` |
| `app.ticker.add(callback)` | `demo.on_tick(cx, callback)` |
| `app.ticker.add(callback, null, UPDATE_PRIORITY.HIGH)` | `demo.on_tick_with(cx, UpdatePriority::HIGH, callback)` |
| `ticker.deltaTime`, `ticker.deltaMS`, `ticker.elapsedMS` | `tick.delta_time`, `tick.delta_ms`, `tick.elapsed_ms` |
| `app.ticker.remove(callback)` | `cx.app.ticker.remove(id)`, with the result of `on_tick` |
| `setTimeout(callback, 500)`, `setInterval`, `clearTimeout(id)` | `demo.set_timeout(500.0, callback)`, `demo.set_interval`, `demo.clear_timer(id)` |
| `node.eventMode = 'static'` | `cx.scene.set_event_mode(node, EventMode::Static)` |
| `node.hitArea = new Rectangle(0, 0, 9, 9)` | `cx.scene.set_hit_area(node, Some(HitArea::Rectangle(Rectangle::new(0.0, 0.0, 9.0, 9.0))))` |
| `node.on('pointerdown', callback)` | `demo.on_event(cx, node, EventType::PointerDown, callback)` |
| `node.once(…)`, `node.on('pointerdowncapture', …)` | `cx.scene.on_with(node, EventType::PointerDown, ListenerOptions { once: true, capture: false }, callback)`, with the trait `SceneEvents`. The callback returns nothing, so `demo::report` has to log its errors |
| `node.off('pointerdown', callback)` | `cx.scene.off(node, id)`, with the result of `on_event` |
| `event.global`, `event.getLocalPosition(node)` | `event.global`, `cx.scene.to_local(node, event.global, None)` |
| `event.target`, `event.currentTarget` | `event.target`, `event.current_target` |
| `node.cursor = 'pointer'` | `cx.scene.set_cursor(node, "pointer")`, with the trait `SceneEvents` |
| `app.renderer.events.cursorStyles.hover = "url('a.png'), auto"` | `cx.app.events.cursor_styles.insert("hover".into(), "url('a.png'), auto".into())` |

### Masks and filters

In `rpixi_core::interface`, and the filters in `rpixi_render::filter`.

| PixiJS | rpixi |
|---|---|
| `node.mask = shape`, `node.mask = null` | `cx.scene.set_mask(node, Some(Mask::new(shape)))`, `set_mask(node, None)` |
| `node.setMask({ mask, inverse: true, channel: 'alpha' })` | `cx.scene.set_mask(node, Some(Mask { inverse: true, channel: MaskChannel::Alpha, ..Mask::new(mask) }))` |
| `node.filters = [filter]`, `node.filterArea = area` | `cx.scene.set_effects(node, Effects { filters: Some([filter].into()), filter_area: Some(area), ..Effects::default() })`. This replaces all effects except for the mask |
| `new BlurFilter({ strength: 8 })`, `blurFilter.strength = 4` | `let blur = BlurFilter::new(8.0);`, `blur.set_strength(4.0)`. `filters` gets `blur.filter()`, and later changes of `blur` apply to it |
| `AlphaFilter`, `ColorMatrixFilter`, `NoiseFilter` | The same names with methods in snake case |
| `new DisplacementFilter({ sprite, scale: 60 })` | `DisplacementFilter::new(cx.scene, sprite)` and `set_scale([60.0, 60.0])` |
| `filter.padding = 10`, `resolution`, `antialias`, `blendMode`, `blendRequired`, `clipToViewport` | Fields of `Filter`: `Filter { padding: 10.0, ..blur.filter() }` |
| `new Filter({ gpuProgram, resources })` | `Filter::new(FilterProgram::Shader(shader))` with `let shader = Shader::new(fragment_source("name", WGSL)).with("timeUniforms", ShaderResource::Uniforms(uniforms.clone()))`. `filters_custom_shader_glsl` is an example |
| `filter.resources.timeUniforms.uniforms.uTime = 1` | `uniforms.set("uTime", 1.0_f32)` with the `UniformGroup` |

### Graphics

In `rpixi_core::graphics`; the styles are in `rpixi_core::interface`. Methods have the names of PixiJS in snake case,
take all arguments in the same order, and can be chained. They work on `&Graphics`, and the scene notices changes by
itself.

| PixiJS | rpixi |
|---|---|
| `new Graphics().rect(0, 0, 9, 9).fill(0xff0000)` | `let shape = Graphics::new(); shape.rect(0.0, 0.0, 9.0, 9.0).fill(0xff_0000); let node = cx.scene.create(shape);` |
| `graphics.clear().circle(…)` later | `if let Some(shape) = cx.scene.view::<Graphics>(node) { shape.clear().circle(…); }` |
| `fill('red')`, `fill({ color: 'red', alpha: 0.5 })` | `fill("red")`, `fill(FillStyle::new("red", 0.5))` |
| `stroke({ width: 2, color: 'red' })` | `stroke(StrokeStyle::new(2.0, "red"))` |
| `stroke({ width: 2, color: 'red', alpha: 0.5, cap: 'round' })` | `stroke(StrokeStyle { cap: LineCap::Round, ..StrokeStyle::new(2.0, FillStyle::new("red", 0.5)) })`. `join`, `alignment` and `pixel_line` are fields as well |
| `moveTo`, `lineTo`, `bezierCurveTo`, `closePath`, `cut` | `move_to`, `line_to`, `bezier_curve_to`, `close_path`, `cut` |
| `poly(points)`, `arc(x, y, radius, start, end)` | `poly([x, y, …], true)`, `arc(x, y, radius, start, end, false)`. What is optional in PixiJS has to be given |
| `star(x, y, 5, radius)`, `regularPoly(x, y, radius, 6)` | `star(x, y, 5, radius, 0.0, 0.0)`, `regular_poly(x, y, radius, 6, 0.0, None)` |
| `graphics.svg(text)` | `shape.svg(text)`, which returns a `Result` |
| `fill(texture)`, `fill(new FillPattern(texture, 'repeat'))` | `fill(texture)`, `fill(Pattern::new(texture))` |
| `new FillGradient({ … })` | `Gradient::new(GradientKind::Linear { start, end }, stops, GradientOptions::default())` with `ColorStop { offset, color: [r, g, b, a] }` |
| `new GraphicsContext()`, `new Graphics(context)` | `GraphicsContext::new()`, `Graphics::from_context(context.clone())`. Clones are the same context |

### Texts

In `rpixi_text`. The fonts that the list has for a demo are there from the start.

| PixiJS | rpixi |
|---|---|
| `new Text({ text, style: { fontSize: 36, fill: 'white' } })` | `cx.scene.create_view(Text::new(text, TextStyle { font_size: 36.0, fill: FillStyle::new("white", 1.0), ..TextStyle::default() }))` |
| `new BitmapText({ text, style: { fontFamily: 'Desyrel' } })` | `cx.scene.create_view(BitmapText::new(text, TextStyle { font_family: vec!["Desyrel".into()], ..BitmapText::default_style() }))`. As in PixiJS, this style is white, and that of `Text` black |
| `anchor: 0.5`, `resolution: 2`, `textureStyle` | `with_anchor(Point::splat(0.5))`, and for `Text` also `with_resolution(2.0)` and `set_texture_style` |
| `text.text = score`, `text.style.fontSize = 20` | `if let Some(text) = cx.scene.view_mut::<Text>(node) { text.set_text(score); text.style_mut().font_size = 20.0; }` |
| `fontFamily: 'Arial, serif'`, `fontWeight: 'bold'` | `font_family: parse_font_families("Arial, serif")`, `font_weight: 700` |
| `fill: gradient` | `fill: FillStyle::new(gradient, 1.0)` |
| `stroke: { color: 'red', width: 5, join: 'round' }` | `stroke: Some(StrokeStyle { join: LineJoin::Round, ..StrokeStyle::new(5.0, "red") })` |
| `dropShadow: true`, `dropShadow: { blur: 4 }` | `drop_shadow: Some(DropShadow::default())`, `Some(DropShadow { blur: 4.0, ..DropShadow::default() })` |
| `tagStyles: { big: { fontSize: 30 } }` | `tag_styles: Some([("big".to_owned(), TagStyle { font_size: Some(30.0), ..TagStyle::default() })].into())` |
| `Assets.load('PixelifySans.ttf')` | `cx.app.assets.load::<Rc<FontAsset>>(url)`. Its name is found in any case, as in CSS |
| `BitmapFont.install({ name, style, resolution: 2 })` | `let mut options = BitmapFontInstallOptions::new(name, style); options.drawing.resolution = 2.0; cx.install_bitmap_font(&options)?;` |

### Shared animation and scenery

The helpers in [`src/common`](src/common) implement the parts of GSAP and the PixiJS examples that the demos use.
Time is in seconds. Keep the animated values between steps. For example, to move a node horizontally over half a second
and fade it at the same time, use the following in the demo's `start` callback after creating the node.

```rust
use crate::common::{At, Ease, PixiProperties, Timeline, Tween};
use rpixi::app::UpdatePriority;

type Motion = Tween<PixiProperties>;
let mut state = PixiProperties::read(cx.scene, node);
let mut timeline = Timeline::<PixiProperties>::default();
timeline.defaults(0.5, Ease::Power2Out);
timeline.add(At::End, Motion::to(|p| &mut p.x, 320.0));
timeline.add(At::Together, Motion::to(|p| &mut p.alpha, 0.5));
demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
    timeline.advance(&mut state, tick.delta_ms / 1000.0);
    state.apply(cx.scene, node)?;
    Ok(())
});
```

| Original | Helper |
|---|---|
| `timeline.addLabel("fall")`, `"fall+=0.2"`, `"-=0.5"` | `timeline.label("fall", At::End)`, `At::Label("fall", 0.2)`, `At::After(-0.5)` |
| `set`, `to`, function values | `Tween::set`, `Tween::to`, `Tween::to_with` evaluates the target when the tween starts |
| `from`, `fromTo` | `Tween::from`, `Tween::from_to` with `Some(&mut state)` for an immediate start value or `None` for `immediateRender: false` |
| `keyframes`, `stagger`, `repeatDelay`, `yoyo` | `Keyframes::value`, `Stagger::offset`, `timeline.repeat(Repeat::Times(count), yoyo, delay)` |
| `gsap.utils.random` | Pass `demo.random()` to `random::range`, `random::integer` or `random::choose` |
| `quickTo`, Physics2D and inertia | `QuickTo::target` and `advance`, `Physics2D::at`, `Inertia::return_to_origin` |

For demos that import `shared/setup.ts`, use `Demo::new(id, start).with_setup(STANDARD_SETUP)` and return
`setup(cx, demo, extra, ready)` from `start`. Pass an array of `UnresolvedAsset` for `extra`, or `[]` for just the
background. `ready` receives the context, demo and loaded assets after the 1280 by 720 stage has been centered
and scaled to fit the window. Use `get_asset_url("circle-blue-fill")` for standard assets. The background has a
`DustMotesFilter` and a `DropShadowFilter`. Their antialiasing and resolution settings are local to those filters.
When adding other filters, apply the original setup's antialiasing and resolution defaults to each filter unless
the filter itself overrides them.

For sprite sheets where the shared ticker advances after drawing, keep an `AnimatedSprite` and choose the priority
of its update callback explicitly. See [the fighter](src/objects/animated_sprite_spritesheet.rs).

## Rules that are easy to miss

- For the performance measurement, many copies of a demo run in one application, and each has a stage of its own. So
  note `demo.stage()` and `demo.screen()` at the start and use them in all callbacks, never those of `cx.app`.
- Add callbacks with `demo.on_tick`, `demo.on_tick_with`, `demo.wait_for` and the others of `DemoApp`, not with
  `cx.app.ticker` and `cx.spawn`. In these, `cx.app.stage()` is the stage of the copy as well. In all others, it is a
  node that is never drawn, and it is an error to add something to it.
- What the original passes to `Application.init` belongs into `Setup`. `size` is only for demos that do not fill the
  window.
- Ask for random numbers with `demo.random()`, in the order of the original. JavaScript evaluates the arguments of a
  call and the fields of an object from left to right.
- Calculate in `f64` what adds up over time, and convert it when it goes to the scene. JavaScript has no `f32`, and
  the difference grows. PixiJS keeps positions as they are, so do not read them back from the scene to go on with
  them.
- Time comes from the ticker or `cx.app.now_ms()`. A clock of the system would not stand still.
- Load everything with `cx.app.assets` and the address of the original. Both programs answer it with the files below
  `reference`. Whatever is spawned with `demo.wait_for` or `cx.spawn` is done before the next step.
- Return errors. They go to the log, and the demo has failed then. A callback of the ticker that fails is called
  again.
- GSAP updates before PixiJS draws and not together with the ticker of the application. Timelines run in
  `demo.on_tick_with`, with the priority that puts them where `gsap` in the list says, usually `UpdatePriority::HIGH`.
- The application draws the stage, at the end of its ticker. The player only notices that. `three_basic-integration`,
  whose original calls `render` for the screen itself, has to leave it to the application, too.
- `demo.on_mouse_move` is `mousemove` on the canvas or window, in whole pixels as in Chrome. `demo.on_control` is what
  an HTML control does.

## HTML and video input

Use `demo.document()` and `demo.canvas()` to build the page on the web. Register its controls with
`demo.on_control`. The player delivers manual and scripted input once per event and waits for its tasks to settle.

Use `demo.on_video_seek` to wait for the frame at the given time in seconds. The player seeks after all input for the
step, before measurement begins. Keep the texture update in `demo.on_tick` so drawing and upload are both timed.
