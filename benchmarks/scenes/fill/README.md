# Filling pixels

Not a result, but a check of the method: sprites that are almost as large as the picture and half transparent keep the
GPU busy and the processor idle. Twice as many have to take twice as long per frame.

| | PixiJS | rpixi |
| --- | --- | --- |
| Texture | one white pixel | the same |
| Each sprite | `scale`, `position`, `alpha`, `tint` | `set_scale`, `set_position`, `set_alpha`, `set_tint` |
| Each frame | nothing | nothing |
