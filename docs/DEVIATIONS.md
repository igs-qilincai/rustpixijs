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
