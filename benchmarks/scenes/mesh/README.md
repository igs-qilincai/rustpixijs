# Mesh with a shader of its own

Not written yet. W4 (b) writes `pixi.js` and `rpixi.rs`, completes `scene.json`, and replaces this text.

- Meshes that share a geometry of 100 triangles, with a shader that bends it by a uniform. Variants: `one-shader`, and
  `materials` with 10 shaders in turn. Numbers: 100, 1000, 5000.
- Each has its own uniform, which changes in every frame.
- PixiJS needs the shader in GLSL and WGSL. All of them have to compute the same.
