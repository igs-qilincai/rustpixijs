# Graphics

Circles, rectangles with an outline, and shapes with a curve, in turn. They stay as they are, or are cleared and drawn
again with another size in every frame.

- **static**: each shape has a context of its own, as if an application had drawn all of them one by one.
- **shared**: shapes, sizes and colors repeat after 192, and those that look the same share one context. The performance
  tips of PixiJS recommend this.
- **rebuilt**: each has a context of its own, which is drawn again in every frame. The tips say that Graphics should not
  be changed all the time, so this is the worst case for both.

| | PixiJS | rpixi |
| --- | --- | --- |
| Each shape | `new Graphics(context)` | `Graphics::from_context` |
| Drawing | `circle`, `rect`, `moveTo`, `bezierCurveTo`, `lineTo`, `closePath`, `fill`, `stroke` | the same functions |
| Each frame | `context.clear()` and the same again | `context.clear()` and the same again |
