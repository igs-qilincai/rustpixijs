//! Meshes, batched and with their own shader.

use crate::bounds::Bounds;
use crate::interface::contract::Stage;
use crate::interface::testing::Step;
use crate::interface::{
    Attribute, BlendMode, Buffer, BufferUsage, ChangeNotifier, ElementDesc, ElementKey,
    EmitContext, Geometry, GeometryRef, Payload, PipeId, PrepareContext, RemoveContext, Shader,
    ShaderResource, ShaderSource, State, StepMode, Structure, UniformGroup, UniformValue,
    UpdateContext, ValidateContext, VertexFormat, View,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Uses the batcher as long as it has no shader. The positions are in a buffer that others can change.
struct Mesh {
    geometry: Geometry,
    positions: Vec<[f32; 2]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    shader: Option<Shader>,
    observing: Option<ChangeNotifier>,
    structure: Option<(usize, Vec<u32>, bool)>,
}

/// What the mesh pipe of the renderer gets.
struct MeshPayload {
    geometry: Geometry,
    shader: Shader,
    state: State,
}

const KEY: ElementKey = ElementKey(0);
const PIPE: PipeId = PipeId("mesh");

impl Mesh {
    fn desc(&self) -> ElementDesc<'_> {
        let geometry = GeometryRef::Mesh {
            positions: &self.positions,
            uvs: &self.uvs,
            indices: &self.indices,
        };
        ElementDesc::new(KEY, geometry)
    }

    fn payload(&self, shader: &Shader) -> Payload {
        Payload::new(MeshPayload {
            geometry: self.geometry.clone(),
            shader: shader.clone(),
            state: State::DEFAULT_2D,
        })
    }

    fn buffer(&self) -> &Buffer {
        &self.geometry.attributes[0].buffer
    }
}

impl View for Mesh {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        let notifier = ctx.notifier();
        self.buffer().observe(&notifier);
        self.observing = Some(notifier);
        self.positions = self.buffer().read(|bytes| {
            let (vertices, _) = bytes.as_chunks::<8>();
            let floats = |&[a, b, c, d, e, f, g, h]: &[u8; 8]| {
                [
                    f32::from_le_bytes([a, b, c, d]),
                    f32::from_le_bytes([e, f, g, h]),
                ]
            };
            vertices.iter().map(floats).collect()
        });
        self.uvs.resize(self.positions.len(), [0.0; 2]);
    }

    fn bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        for [x, y] in &self.positions {
            bounds.add_frame(*x, *y, *x, *y, None);
        }
        bounds
    }

    fn validate(&mut self, _ctx: &mut ValidateContext<'_>) -> Structure {
        let structure = Some((
            self.positions.len(),
            self.indices.clone(),
            self.shader.is_some(),
        ));
        if self.structure == structure {
            return Structure::Unchanged;
        }
        self.structure = structure;
        Structure::Changed
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        match &self.shader {
            Some(shader) => ctx.custom(KEY, PIPE, BlendMode::Inherit, self.payload(shader)),
            None => ctx.element(&self.desc()),
        }
    }

    fn update(&self, ctx: &mut UpdateContext<'_>) {
        match &self.shader {
            Some(shader) => ctx.custom(KEY, self.payload(shader)),
            None => ctx.element(&self.desc()),
        }
    }

    fn removed(&mut self, _ctx: &mut RemoveContext<'_>) {
        if let Some(notifier) = self.observing.take() {
            self.buffer().stop_observing(&notifier);
        }
    }
}

fn triangle(x: f32) -> Vec<u8> {
    let floats = [x, 0.0, x + 1.0, 0.0, x, 1.0_f32];
    floats
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[test]
fn a_mesh_follows_its_buffer_and_can_change_to_its_own_shader() {
    let mut stage = Stage::new();
    let buffer = Buffer::new(BufferUsage::Vertex, triangle(0.0));
    let node = stage.add(Mesh {
        geometry: Geometry {
            attributes: vec![Attribute {
                name: "aPosition".into(),
                buffer: buffer.clone(),
                format: VertexFormat::Float32x2,
                stride: 0,
                offset: 0,
                step: StepMode::Vertex,
            }],
            ..Geometry::default()
        },
        positions: Vec::new(),
        uvs: Vec::new(),
        indices: vec![0, 1, 2],
        shader: None,
        observing: None,
        structure: None,
    });
    stage.frame();
    buffer.write(0, &2.0_f32.to_le_bytes()).unwrap();
    assert!(!stage.frame());
    assert_eq!(stage.element(node, 0).positions[0], [2.0, 0.0]);
    assert!(buffer.write(21, &[0; 4]).is_err());

    let uniforms = UniformGroup::new([("uTime", UniformValue::F32(0.0))]);
    let source = ShaderSource::new("wave", "// WGSL");
    let shader = Shader::new(source).with("wave", ShaderResource::Uniforms(uniforms.clone()));
    stage.scene.view_mut::<Mesh>(node).unwrap().shader = Some(shader);
    assert!(stage.frame());
    // Uniforms are shared, so the pipe sees them without any work of the scene.
    uniforms.set("uTime", 1.0).unwrap();
    buffer.replace(triangle(5.0)).unwrap();
    assert!(!stage.frame());
    let steps = &stage.renderer.recording().steps;
    let payload = steps.iter().find_map(|step| match step {
        Step::Custom { pipe, payload, .. } if *pipe == PIPE => payload.get::<MeshPayload>(),
        _ => None,
    });
    let payload = payload.unwrap();
    let Some(ShaderResource::Uniforms(seen)) = payload.shader.get("wave") else {
        panic!("the uniforms are missing");
    };
    assert_eq!(seen.get("uTime"), Some(UniformValue::F32(1.0)));
    assert_eq!(payload.geometry.attributes[0].buffer.id(), buffer.id());
    assert_eq!(payload.state.blend, BlendMode::Inherit);
}
