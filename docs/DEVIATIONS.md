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
