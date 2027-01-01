# Many textures in turn

Each sprite has the next of 64 textures with a source of their own. Both sides have room for 16 textures in a batch, so
every 16 sprites take a draw call. They move from side to side, or stay as they are.

| | PixiJS | rpixi |
| --- | --- | --- |
| Pictures | 64 `BufferImageSource` | 64 textures of `textures.create` |
| Each sprite | `new Sprite({ texture, anchor: 0.5 })` | `Sprite::new`, `set_anchor` |
| Each frame | `position.set` | `set_position` |

An application would use a spritesheet instead, as the performance tips of PixiJS say. This is for those that cannot.
