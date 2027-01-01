# Graphics

Circles, rectangles with an outline, and shapes with a curve, in turn. Each has a context of its own. They stay as they
are, or are cleared and drawn again with another size in every frame.

| | PixiJS | rpixi |
| --- | --- | --- |
| Each shape | `new Graphics(context)` | `Graphics::from_context` |
| Drawing | `circle`, `rect`, `moveTo`, `bezierCurveTo`, `lineTo`, `closePath`, `fill`, `stroke` | the same functions |
| Each frame | `context.clear()` and the same again | `context.clear()` and the same again |

The performance tips of PixiJS say that Graphics should not be changed all the time, so the second variant is the worst
case for both.
