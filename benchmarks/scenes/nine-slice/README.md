# NineSliceSprite

Both engines draw 100, 1,000 or 10,000 panels from the same generated 16 × 16 image with four-pixel borders.
The panels start at integer positions from the shared random generator with seed 13. Each panel uses 16 vertices
and 54 indices in the ordinary sprite batch.

The static variant keeps the initial layout. The resizing variant changes both dimensions on every frame with
`NineSliceSprite.setSize` and `NineSliceSprite::set_size`. Width goes from 18 to 50 and back every 64 frames,
height from 14 to 30 and back every 32 frames. Each successive panel starts one frame later in these cycles.
