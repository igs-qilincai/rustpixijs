// One indexed grid, with an animated bend per mesh. See also rpixi.rs.
import { SIZE } from '/page/size.js';

function grid(PIXI, cell) {
    const aPosition = [];
    const aUV = [];
    const indices = [];
    for (let y = 0; y <= 5; y++) {
        for (let x = 0; x <= 10; x++) {
            aPosition.push(x * cell, y * cell);
            aUV.push(x / 10, y / 5);
            if (x < 10 && y < 5) {
                const i = 11 * y + x;
                indices.push(i, i + 1, i + 12, i, i + 12, i + 11);
            }
        }
    }
    return new PIXI.Geometry({ attributes: { aPosition, aUV }, indexBuffer: new Uint32Array(indices) });
}

function program(_, index) {
    const blue = (index + 3) / 16;
    const gl = {
        vertex: `
            in vec2 aPosition;
            in vec2 aUV;
            out vec2 vUV;
            uniform mat3 uProjectionMatrix;
            uniform mat3 uWorldTransformMatrix;
            uniform mat3 uTransformMatrix;
            uniform float uBend;
            void main() {
                float x = aUV.x * 2.0 - 1.0;
                vec2 pos = aPosition + vec2(0.0, uBend * (1.0 - x * x));
                mat3 mvp = uProjectionMatrix * uWorldTransformMatrix * uTransformMatrix;
                gl_Position = vec4((mvp * vec3(pos, 1.0)).xy, 0.0, 1.0);
                vUV = aUV;
            }
        `,
        fragment: `
            in vec2 vUV;
            void main() { gl_FragColor = vec4(vUV, ${blue}, 1.0); }
        `,
    };
    const gpu = {
        vertex: {
            entryPoint: 'vs_main',
            source: `
                struct GlobalUniforms {
                    uProjectionMatrix: mat3x3<f32>,
                    uWorldTransformMatrix: mat3x3<f32>,
                    uWorldColorAlpha: vec4<f32>,
                    uResolution: vec2<f32>,
                }
                @group(0) @binding(0) var<uniform> globalUniforms: GlobalUniforms;
                struct LocalUniforms {
                    uTransformMatrix: mat3x3<f32>,
                    uColor: vec4<f32>,
                    uRound: f32,
                }
                @group(1) @binding(0) var<uniform> localUniforms: LocalUniforms;
                struct Warp { uBend: f32, }
                @group(2) @binding(0) var<uniform> warp: Warp;
                struct Vertex {
                    @builtin(position) position: vec4<f32>,
                    @location(0) uv: vec2<f32>,
                }
                @vertex fn vs_main(@location(0) aPosition: vec2<f32>, @location(1) aUV: vec2<f32>) -> Vertex {
                    let x = aUV.x * 2. - 1.;
                    let pos = aPosition + vec2f(0., warp.uBend * (1. - x * x));
                    let mvp = globalUniforms.uProjectionMatrix * globalUniforms.uWorldTransformMatrix * localUniforms.uTransformMatrix;
                    return Vertex(vec4f((mvp * vec3f(pos, 1.)).xy, 0., 1.), aUV);
                }
            `,
        },
        fragment: {
            entryPoint: 'fs_main',
            source: `
                @fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
                    return vec4f(uv, ${blue}, 1.);
                }
            `,
        },
    };
    return { gl, gpu };
}

export function create({ PIXI, stage }, { count, params: { programs } }) {
    if (programs !== 1 && programs !== 10) throw new Error('expected one or ten programs');
    const sources = Array.from({ length: programs }, program);
    const [columns, cell] = count <= 100 ? [10, 8] : count <= 1000 ? [40, 2] : [100, 1];
    const rows = Math.ceil(count / columns);
    const geometry = grid(PIXI, cell);
    const uniforms = [];
    for (let i = 0; i < count; i++) {
        const warp = new PIXI.UniformGroup({ uBend: { value: 0, type: 'f32' } });
        const shader = PIXI.Shader.from({ ...sources[i % programs], resources: { warp } });
        const mesh = new PIXI.Mesh({ geometry, shader });
        const x = Math.floor(((2 * (i % columns) + 1) * SIZE[0]) / (2 * columns));
        const y = Math.floor(((2 * Math.floor(i / columns) + 1) * SIZE[1]) / (2 * rows));
        mesh.position.set(x - 5 * cell, y - Math.floor((5 * cell) / 2));
        stage.addChild(mesh);
        uniforms.push(warp.uniforms);
    }
    return (step) => {
        for (let i = 0; i < uniforms.length; i++) {
            const phase = (step + 3 * i) % 127;
            uniforms[i].uBend = (phase - 63) / 16;
        }
    };
}
