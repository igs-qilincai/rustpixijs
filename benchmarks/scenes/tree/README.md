# Deep tree

Chains of 50 containers in each other, each with a sprite. In every frame, 1 % or all of the containers get another
rotation, and with them all that are below. The 1 % are spread over the whole tree and others each time.

| | PixiJS | rpixi |
| --- | --- | --- |
| Each link | `new Container()` with a `Sprite` and the next one | `NodeKind::Container` with a `Sprite` and the next one |
| Each frame | `rotation` of every hundredth or every container | `set_rotation` of the same |

The number of objects is that of the containers. There are as many sprites.
