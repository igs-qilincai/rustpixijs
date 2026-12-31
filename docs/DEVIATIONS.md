# Deviations from PixiJS

rpixi follows the behavior of PixiJS 8.24.0. Where upstream is clearly wrong and a fix does not change any reference
picture, rpixi may deviate after approval. Every approved deviation is listed here.

## Fast global bounds of a nested render group

- **Upstream:** `getFastGlobalBounds` called on a render group inside another one applies the transform of that group
  twice: first relative to the parent group, then again as part of its world transform
  (`src/scene/container/container-mixins/getFastGlobalBoundsMixin.ts`).
- **rpixi:** applies it once, so that the result matches where the content is drawn.
- **Example:** a nested group at x = 100 with children that are 100 wide spans x 100 to 200. Upstream returns
  200 to 300.
- **Ported test:** "should measure correctly multiple children" in
  `src/scene/container/__tests__/getGlobalFastBounds.test.ts` expects the corrected values.
