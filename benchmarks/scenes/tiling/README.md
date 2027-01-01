# TilingSprite

Each rectangle is 200 by 100 logical pixels and repeats the first 16 by 16 disc. Even indices
use a complete image from `singles(1)`, odd ones the first frame from `sheet(1)`. Alternating
the two exercises the whole-image and atlas paths in the same order on both sides.

Both variants start with zero tile offsets. The scrolling variant advances the pattern one pixel
horizontally and two vertically per frame, wrapping every 16 steps. The rectangles themselves
stay at integer positions from the same random sequence (seed 13). Counts are 10, 100 and 1000.
