# Hit test

The pointer moves 100 times per frame, line by line over 10,000 interactive sprites below one container.

- **flat**: only the stage listens to `pointermove`.
- **hover**: every sprite also listens to `pointerover` and `pointerout`, and becomes half transparent in between.
- **global**: every sprite also listens to `globalpointermove`.

| | PixiJS | rpixi |
| --- | --- | --- |
| Input | `input.js` dispatches `PointerEvent` to the canvas | the same in browsers; `send_event` on the desktop |
| Each sprite | `eventMode: 'static'`, `on` | `set_event_mode`, `on` |
| Each frame | moves and scales the marker | the same |

A marker shows where the last movement was, and by its size how often a listener was called. So the comparison of the
pictures also shows that both sides had the same events. The marker is small: when PixiJS called no listener of
`globalpointermove`, only 64 pixels were different. So none may differ (`maxShare` in `scene.json`). Both find what is
under the pointer in what was drawn last into the canvas, so the stage is drawn there once.

On the desktop there are no events of a browser to create and dispatch, so R-N does less here.
