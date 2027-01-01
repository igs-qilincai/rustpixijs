# Masks

Every container holds ten sprites from one sheet in two rows of five. The mask is another child of that container.
All containers move horizontally by the same offset, from −32 to 31 pixels in 64 frames. Both sides start with
seed 5 and place the containers at whole pixels so that the masks cut through the same pixels on each side.
The regular counts are 10, 100 and 500 containers. The driver tries 1000 if 500 still fit in a frame at 60 fps.

| Operation | PixiJS | rpixi |
| --- | --- | --- |
| A picture centered in each 20 × 20 cell | `Sprite` with `anchor: 0.5` | `Sprite::new` and `set_anchor` |
| Rectangle or circle, drawn once for all masks | `new Graphics(context)` | `Graphics::from_context` |
| Sprite, with one texture shared by all masks | `BufferImageSource` and `Texture` | `TextureLibrary::create` and `Texture::from` |
| Clip all ten sprites | `container.mask` | `set_mask` with `Mask::new` |
| Move the container and its mask together | `position.set` | `set_position` |

Both sides choose the mask method automatically. These are the expected counts for N containers once the target
has its stencil buffer. The browser tests check draw calls on every frame and render passes on the last WebGPU frame.

| Variant | PixiJS method and draws | rpixi method and draws | WebGPU passes on each side |
| --- | --- | --- | --- |
| `rectangle` | Stencil, 3N | Scissor, N | 1 |
| `circle` | Stencil, 3N | Stencil, 3N | 1 |
| `sprite` | Alpha mask, 2N | Alpha mask, 2N | 2N + 1 |

A stencil mask draws its shape before and after the batch of sprites. rpixi recognizes the axis-aligned 76 × 28
rectangle and clips with a scissor instead. The circle has radius 30 and clips the outer columns.

The sprite mask has a 100 × 40 grayscale texture computed from the distance to its nearest edge. The red channel
increases from 0 to 255 over 16 pixels. Alpha stays opaque because the default mask uses red multiplied by alpha.
Each container draws into a texture and then applies its mask. The extra pass clears the destination.
