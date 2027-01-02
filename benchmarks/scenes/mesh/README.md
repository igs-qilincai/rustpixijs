# Meshes with a custom vertex shader

Every mesh draws the same indexed grid of ten by five cells, with 66 vertices and 100 triangles.
Both sides share the position, UV and index buffers. They arrange 100, 1,000 or 5,000 meshes in
10, 40 or 100 columns. A cell spans 8, 2 or 1 pixels respectively. Antialiasing is off.

Each mesh has its own uniform group. Every frame changes its vertical bend, with a phase offset
based on the mesh index. The vertex shader applies a parabola across the grid. The fragment shader
writes the interpolated UV coordinates as red and green, and a material-specific constant as blue.
The GLSL and WGSL programs in PixiJS use the same transforms and arithmetic as the WGSL program in rpixi.

The `one-shader` variant shares one program across the whole scene. The `materials` variant alternates
ten programs in draw order. Each mesh needs one draw call in both variants. The smallest case therefore
uses 100 draw calls in a single render pass.
