# Sprites

Sprites with 16 pictures of one sheet, which move and turn, or stay as they are. Everything fits into one draw call.

| | PixiJS | rpixi |
| --- | --- | --- |
| Pictures | `Texture` with a `frame` of one source | `Texture` with a `TextureFrame` of one source |
| Each sprite | `new Sprite({ texture, anchor: 0.5 })` | `Sprite::new`, `set_anchor` |
| Each frame | `position.set`, `rotation` | `set_position`, `set_rotation` |

Both keep places and speeds as 64-bit numbers of their own. rpixi takes 32-bit numbers, so a few pixels at edges differ.
