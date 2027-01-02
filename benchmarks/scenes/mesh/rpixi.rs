//! One indexed grid, with an animated bend per mesh. See also `pixi.js`.

use rpixi::app::Context;
use rpixi::{
    GLOBAL_UNIFORMS_WGSL, Geometry, LOCAL_UNIFORMS_WGSL, Mesh, Shader, ShaderResource,
    ShaderSource, UniformGroup, UniformValue, mesh_geometry,
};
use rpixi_core::interface::NodeId;
use serde::Deserialize;

use crate::scene::{Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    programs: usize,
}

fn grid(cell: f32) -> Geometry {
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for y in 0..=5 {
        for x in 0..=10 {
            positions.push([x as f32 * cell, y as f32 * cell]);
            uvs.push([x as f32 / 10., y as f32 / 5.]);
            if x < 10 && y < 5 {
                let i = 11 * y + x;
                indices.extend([i, i + 1, i + 12, i, i + 12, i + 11]);
            }
        }
    }
    mesh_geometry(&positions, &uvs, Some(&indices))
}

fn program(index: usize) -> ShaderSource {
    let blue = (index + 3) as f32 / 16.;
    let code = format!("
        {GLOBAL_UNIFORMS_WGSL}
        {LOCAL_UNIFORMS_WGSL}
        struct Warp {{ uBend: f32 }}
        @group(2) @binding(0) var<uniform> warp: Warp;
        struct Vertex {{ @builtin(position) position: vec4f, @location(0) uv: vec2f }}
        @vertex fn vs_main(@location(0) aPosition: vec2f, @location(1) aUV: vec2f) -> Vertex {{
            let x = aUV.x * 2. - 1.;
            let pos = aPosition + vec2f(0., warp.uBend * (1. - x * x));
            let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix * localUniforms.uTransformMatrix;
            return Vertex(vec4f((mvp * vec3f(pos,1.)).xy,0.,1.),aUV);
        }}
        @fragment fn fs_main(@location(0) uv: vec2f) -> @location(0) vec4f {{
            return vec4f(uv,{blue},1.);
        }}
    ");
    ShaderSource::new("bent grid", code)
}

struct Grids(Vec<UniformGroup>);

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { programs } = options.params()?;
    if !matches!(programs, 1 | 10) {
        return Err("expected one or ten programs".into());
    }
    let sources = (0..programs).map(program).collect::<Vec<_>>();
    let (columns, cell) = match options.count {
        0..=100 => (10, 8),
        101..=1000 => (40, 2),
        _ => (100, 1),
    };
    let rows = options.count.div_ceil(columns);
    let geometry = grid(cell as f32);
    let mut uniforms = Vec::with_capacity(options.count);
    for i in 0..options.count {
        let group = UniformGroup::new([("uBend", UniformValue::F32(0.))]);
        let shader = Shader::new(sources[i % programs].clone())
            .with("warp", ShaderResource::Uniforms(group.clone()));
        let mesh = cx
            .scene
            .create_view(Mesh::with_shader(geometry.clone(), shader));
        let x = (2 * (i % columns) + 1) * SIZE[0] as usize / (2 * columns);
        let y = (2 * (i / columns) + 1) * SIZE[1] as usize / (2 * rows);
        cx.scene.set_position(
            mesh,
            [
                x as f32 - (5 * cell) as f32,
                y as f32 - (5 * cell / 2) as f32,
            ],
        )?;
        cx.scene.add_child(stage, mesh)?;
        uniforms.push(group);
    }
    Ok(Box::new(Grids(uniforms)))
}

impl Content for Grids {
    fn change(&mut self, _: &mut Context<'_>, step: u32) -> Result<(), Error> {
        for (i, group) in self.0.iter().enumerate() {
            let phase = (step as u64 + 3 * i as u64) % 127;
            group.set("uBend", UniformValue::F32((phase as f32 - 63.) / 16.))?;
        }
        Ok(())
    }
}
