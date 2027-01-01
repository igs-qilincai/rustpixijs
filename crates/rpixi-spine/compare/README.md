# Comparing Spine playback

See [the crate README](../README.md#tests) for commands, licensing and comparison thresholds. Keep the exports,
rendered pictures, bone matrices and vertex data local.

## A slot mask on the first draw

The official Spine pipe can add a graphics mask during its first build, after PixiJS has updated the group transforms.
On WebGPU and WebGL2 this can leave that mask at the origin for one draw. rpixi uses the parent transform immediately.

The reference page checks the mask before it sees any rpixi output. At update zero only, a slot mask with an
identity local transform, an identity group transform and a nonidentity parent transform triggers one additional
draw of the same stage. The animation and skeleton stay at the original time. All attached masks must then match
their parent transforms. The parent, holder, pose and geometry must remain unchanged. A changed pixel outside
the affected squares' bounding rectangles also invalidates the run.

The regular comparison uses the corrected draw against the same single rpixi frame. The original draw undergoes
a separate pixel comparison with the same rules. The summary counts redraws per official backend and original
comparisons per affected rpixi backend. Under `target/spine/pictures/` each affected shot retains the original
`p_*-first.png`, the normal pictures and a `mask-trace.json` with both transforms, pixel changes and original
comparison results. This happens even without `--keep`. A new run clears `target/spine/`.
