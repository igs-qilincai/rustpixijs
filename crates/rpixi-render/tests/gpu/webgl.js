// Watches the state of WebGL2 contexts.

const GL = WebGL2RenderingContext;
const { getContext } = OffscreenCanvas.prototype;
const DRAWS = ['drawArrays', 'drawArraysInstanced', 'drawElements', 'drawElementsInstanced'];
const UPLOADS = ['texSubImage2D', 'texStorage2D', 'copyTexSubImage2D'];
/** They only depend on framebuffers. */
const CLEARS = ['clear', 'clearBufferfv', 'clearBufferiv', 'clearBufferuiv', 'clearBufferfi', 'blitFramebuffer'];
const COLORS = [0, 1, 2].map((index) => GL.COLOR_ATTACHMENT0 + index);

/** What is attached to a point of a bound framebuffer. */
function attachmentOf(gl, target, point) {
    const get = (name) => gl.getFramebufferAttachmentParameter(target, point, name);
    const type = get(gl.FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE);
    const object = type === gl.NONE ? null : get(gl.FRAMEBUFFER_ATTACHMENT_OBJECT_NAME);
    if (type !== gl.TEXTURE) return [object, 0, 0];
    return [object, get(gl.FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL), get(gl.FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER)];
}

/** What a program does, apart from its identity. */
function describe(gl, program) {
    const list = (count, describe) =>
        Array.from({ length: gl.getProgramParameter(program, count) }, (_, index) => describe(index)).sort();
    const sources = gl.getAttachedShaders(program).map((shader) => gl.getShaderSource(shader));
    const attributes = list(gl.ACTIVE_ATTRIBUTES, (index) => {
        const { name } = gl.getActiveAttrib(program, index);
        return [name, gl.getAttribLocation(program, name)].join();
    });
    const uniforms = list(gl.ACTIVE_UNIFORMS, (index) => {
        const { name } = gl.getActiveUniform(program, index);
        const location = gl.getUniformLocation(program, name);
        return [name, location && gl.getUniform(program, location)].join();
    });
    const blocks = list(gl.ACTIVE_UNIFORM_BLOCKS, (index) => [
        gl.getActiveUniformBlockName(program, index),
        gl.getActiveUniformBlockParameter(program, index, gl.UNIFORM_BLOCK_BINDING),
    ].join());
    return JSON.stringify([sources, attributes, uniforms, blocks]);
}

/**
 * Lets the draw calls and uploads of a context throw an exception if its state is not what was asked for. The calls are
 * seen before anything below can drop or delay them.
 */
export function check(gl) {
    const real = {};
    for (const name in GL.prototype) {
        if (typeof gl[name] === 'function') real[name] = (...values) => GL.prototype[name].apply(gl, values);
        else if (typeof gl[name] === 'number') real[name] = gl[name];
    }

    // Only holds what is known.
    let unit;
    const state = new Map(), textures = new Map(), samplers = new Map(), attributes = new Map(), ranges = new Map();
    /** The points of each framebuffer, with an object, a level and a layer. */
    const attachments = new Map();
    let levels = new WeakMap();
    gl.canvas.addEventListener('webglcontextrestored', () => {
        unit = undefined;
        for (const map of [state, textures, samplers, attributes, ranges, attachments]) map.clear();
        levels = new WeakMap();
    });
    const attribute = (index) => {
        if (!attributes.has(index)) attributes.set(index, new Map());
        return attributes.get(index);
    };
    const forgetValue = (map, value) => map.forEach((other, key) => other === value && map.delete(key));
    const pointer = (index, size, type, normalized, integer, stride, offset) => {
        const values = attribute(index);
        if (!state.has(gl.ARRAY_BUFFER_BINDING)) return values.clear();
        values.set(gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, state.get(gl.ARRAY_BUFFER_BINDING));
        values.set(gl.VERTEX_ATTRIB_ARRAY_SIZE, size).set(gl.VERTEX_ATTRIB_ARRAY_TYPE, type);
        values.set(gl.VERTEX_ATTRIB_ARRAY_NORMALIZED, normalized).set(gl.VERTEX_ATTRIB_ARRAY_INTEGER, integer);
        values.set(gl.VERTEX_ATTRIB_ARRAY_STRIDE, stride).set(gl.VERTEX_ATTRIB_ARRAY_POINTER, offset);
    };

    const bindingOf = (target) =>
        target === gl.READ_FRAMEBUFFER ? gl.READ_FRAMEBUFFER_BINDING : gl.DRAW_FRAMEBUFFER_BINDING;
    const attach = (target, point, object = null, level = 0, layer = 0) => {
        const framebuffer = state.get(bindingOf(target));
        if (framebuffer === undefined) return attachments.clear();
        if (framebuffer === null) return;
        if (!attachments.has(framebuffer)) attachments.set(framebuffer, new Map());
        const points = point === gl.DEPTH_STENCIL_ATTACHMENT ? [gl.DEPTH_ATTACHMENT, gl.STENCIL_ATTACHMENT] : [point];
        const value = object === null ? [null, 0, 0] : [object, level, layer];
        for (const point of points) attachments.get(framebuffer).set(point, value);
    };
    /** Deleting an object only takes it away from the framebuffers that are bound. */
    const detach = (object) => {
        const bound = [gl.DRAW_FRAMEBUFFER_BINDING, gl.READ_FRAMEBUFFER_BINDING].map((name) => state.get(name));
        for (const [framebuffer, points] of attachments) {
            for (const [point, [other]] of points) {
                if (other !== object) continue;
                if (bound.includes(framebuffer)) points.set(point, [null, 0, 0]);
                else points.delete(point);
            }
        }
    };

    const watched = {
        bindFramebuffer(target, framebuffer) {
            if (target !== gl.READ_FRAMEBUFFER) state.set(gl.DRAW_FRAMEBUFFER_BINDING, framebuffer ?? null);
            if (target !== gl.DRAW_FRAMEBUFFER) state.set(gl.READ_FRAMEBUFFER_BINDING, framebuffer ?? null);
        },
        framebufferTexture2D: (target, point, _, texture, level) => attach(target, point, texture, level),
        framebufferTextureLayer: (target, point, texture, level, layer) => attach(target, point, texture, level, layer),
        framebufferRenderbuffer: (target, point, _, buffer) => attach(target, point, buffer),
        deleteRenderbuffer: detach,
        deleteFramebuffer(framebuffer) {
            attachments.delete(framebuffer);
            for (const name of [gl.DRAW_FRAMEBUFFER_BINDING, gl.READ_FRAMEBUFFER_BINDING]) {
                if (state.get(name) === framebuffer) state.set(name, null);
            }
        },
        useProgram: (program) => state.set(gl.CURRENT_PROGRAM, program ?? null),
        activeTexture: (texture) => (unit = texture),
        bindTexture: (target, texture) => target === gl.TEXTURE_2D && unit && textures.set(unit, texture ?? null),
        texParameteri(target, name, value) {
            if (target !== gl.TEXTURE_2D) return;
            const texture = textures.get(unit);
            if (!texture) return void (levels = new WeakMap());
            if (!levels.has(texture)) levels.set(texture, new Map());
            levels.get(texture).set(name, value);
        },
        bindSampler: (index, sampler) => samplers.set(gl.TEXTURE0 + index, sampler ?? null),
        bindBuffer(target, buffer) {
            if (target === gl.ARRAY_BUFFER) state.set(gl.ARRAY_BUFFER_BINDING, buffer ?? null);
            if (target === gl.ELEMENT_ARRAY_BUFFER) state.set(gl.ELEMENT_ARRAY_BUFFER_BINDING, buffer ?? null);
        },
        bindBufferRange(target, index, buffer, offset, size) {
            if (target === gl.UNIFORM_BUFFER) ranges.set(index, [buffer, offset, size]);
        },
        bindBufferBase: () => ranges.clear(),
        enableVertexAttribArray: (index) => attribute(index).set(gl.VERTEX_ATTRIB_ARRAY_ENABLED, true),
        disableVertexAttribArray: (index) => attribute(index).set(gl.VERTEX_ATTRIB_ARRAY_ENABLED, false),
        vertexAttribPointer: (index, size, type, normalized, stride, offset) =>
            pointer(index, size, type, normalized, false, stride, offset),
        vertexAttribIPointer: (index, size, type, stride, offset) =>
            pointer(index, size, type, false, true, stride, offset),
        vertexAttribDivisor: (index, divisor) => attribute(index).set(gl.VERTEX_ATTRIB_ARRAY_DIVISOR, divisor),
        bindVertexArray() {
            attributes.clear();
            state.delete(gl.ELEMENT_ARRAY_BUFFER_BINDING);
        },
        enable: (capability) => state.set(capability, true),
        disable: (capability) => state.set(capability, false),
        blendEquation: (mode) => state.set(gl.BLEND_EQUATION_RGB, mode).set(gl.BLEND_EQUATION_ALPHA, mode),
        blendEquationSeparate: (color, alpha) =>
            state.set(gl.BLEND_EQUATION_RGB, color).set(gl.BLEND_EQUATION_ALPHA, alpha),
        blendFunc(source, target) {
            state.set(gl.BLEND_SRC_RGB, source).set(gl.BLEND_SRC_ALPHA, source);
            state.set(gl.BLEND_DST_RGB, target).set(gl.BLEND_DST_ALPHA, target);
        },
        blendFuncSeparate(source, target, sourceAlpha, targetAlpha) {
            state.set(gl.BLEND_SRC_RGB, source).set(gl.BLEND_SRC_ALPHA, sourceAlpha);
            state.set(gl.BLEND_DST_RGB, target).set(gl.BLEND_DST_ALPHA, targetAlpha);
        },
        colorMask: (...values) => state.set(gl.COLOR_WRITEMASK, values.join()),
        deleteTexture(texture) {
            forgetValue(textures, texture);
            detach(texture);
        },
        deleteSampler: (sampler) => forgetValue(samplers, sampler),
        deleteProgram: () => state.delete(gl.CURRENT_PROGRAM),
        deleteBuffer(buffer) {
            forgetValue(state, buffer);
            attributes.clear();
            ranges.clear();
        },
    };

    const compare = (call) => {
        if (real.isContextLost()) return;
        const expect = (what, actual, expected) => {
            if (expected !== undefined && actual !== expected) {
                throw new Error(`${call}: ${what} is ${actual} instead of ${expected}`);
            }
        };
        for (const target of [gl.DRAW_FRAMEBUFFER, gl.READ_FRAMEBUFFER]) {
            const framebuffer = state.get(bindingOf(target));
            if (framebuffer === undefined) continue;
            expect('a framebuffer', real.getParameter(bindingOf(target)), framebuffer);
            for (const [point, expected] of (framebuffer && attachments.get(framebuffer)) ?? []) {
                const actual = attachmentOf(real, target, point);
                ['object', 'level', 'layer'].forEach((what, index) =>
                    expect(`the ${what} attached to ${point}`, actual[index], expected[index]));
            }
        }
        if (CLEARS.includes(call)) return;
        for (const [name, expected] of state) {
            if (name === gl.CURRENT_PROGRAM) {
                const program = real.getParameter(name);
                if (program !== expected) {
                    const [actual, wanted] = [program, expected].map((program) => program && describe(real, program));
                    expect('the program', actual, wanted);
                }
            } else {
                const value = real.getParameter(name);
                expect(name, Array.isArray(value) ? value.join() : value, expected);
            }
        }
        const active = real.getParameter(gl.ACTIVE_TEXTURE);
        // Draw calls do not depend on it.
        if (UPLOADS.includes(call)) expect('the active unit', active, unit);
        for (const [unit, texture] of textures) {
            real.activeTexture(unit);
            expect(`the texture of unit ${unit}`, real.getParameter(gl.TEXTURE_BINDING_2D), texture);
            for (const [name, value] of (texture && levels.get(texture)) ?? []) {
                expect(`parameter ${name} of a texture`, real.getTexParameter(gl.TEXTURE_2D, name), value);
            }
        }
        for (const [unit, sampler] of samplers) {
            real.activeTexture(unit);
            expect(`the sampler of unit ${unit}`, real.getParameter(gl.SAMPLER_BINDING), sampler);
        }
        real.activeTexture(active);
        for (const [index, [buffer, offset, size]] of ranges) {
            const get = (name) => real.getIndexedParameter(name, index);
            expect(`uniform buffer ${index}`, get(gl.UNIFORM_BUFFER_BINDING), buffer);
            expect(`the start of uniform buffer ${index}`, get(gl.UNIFORM_BUFFER_START), offset);
            expect(`the size of uniform buffer ${index}`, get(gl.UNIFORM_BUFFER_SIZE), size);
        }
        for (const [index, values] of attributes) {
            // Uploads do not depend on them.
            if (UPLOADS.includes(call)) break;
            for (const [name, value] of values) {
                const actual =
                    name === gl.VERTEX_ATTRIB_ARRAY_POINTER
                        ? real.getVertexAttribOffset(index, name)
                        : real.getVertexAttrib(index, name);
                expect(`parameter ${name} of attribute ${index}`, actual, value);
            }
        }
    };

    for (const name of new Set([...Object.keys(watched), ...DRAWS, ...UPLOADS, ...CLEARS])) {
        gl[name] = (...values) => {
            watched[name]?.(...values);
            const result = Object.getPrototypeOf(gl)[name].apply(gl, values);
            // It still is what it was during the call, and now nothing is delayed.
            if (!(name in watched)) compare(name);
            return result;
        };
    }
}

/** What wgpu calls to ask whether the GPU is done. How often depends on how fast that is. */
const QUESTIONS = new Set(['getSyncParameter', 'isContextLost']);

/**
 * Counts the calls that reach the browser, by name and `all` together except for {@link QUESTIONS}. Only those that a
 * filter lets through if it is installed later.
 */
export function count(gl) {
    const counts = { all: 0 };
    const counted = Object.create(GL.prototype);
    for (const name in GL.prototype) {
        if (typeof gl[name] !== 'function') continue;
        counts[name] = 0;
        counted[name] = function (...values) {
            if (!QUESTIONS.has(name)) counts.all++;
            counts[name]++;
            return GL.prototype[name].apply(this, values);
        };
    }
    Object.setPrototypeOf(gl, counted);
    return counts;
}

/** The sources of all shaders that the context of a canvas compiles from now on. */
export function shaderSources(canvas) {
    const sources = [];
    const gl = canvas.getContext('webgl2', { antialias: false });
    gl.shaderSource = (shader, source) => {
        sources.push(source);
        Object.getPrototypeOf(gl).shaderSource.call(gl, shader, source);
    };
    return sources;
}

/** Checks every context that is created from now on. */
export function checkAll() {
    const known = new WeakSet();
    for (const { prototype } of [HTMLCanvasElement, OffscreenCanvas]) {
        const { getContext } = prototype;
        prototype.getContext = function (...values) {
            const context = getContext.apply(this, values);
            if (context instanceof GL && !known.has(context)) {
                known.add(context);
                check(context);
            }
            return context;
        };
    }
}

const VERTEX = `#version 300 es
    layout(location = 0) in vec2 position;
    layout(location = 1) in vec4 color;
    layout(location = 2) in uint slot;
    uniform uint first;
    out vec4 tint;
    void main() {
        gl_Position = vec4(position + float(first) * 0.1, 0.0, 1.0);
        gl_PointSize = 3.0;
        tint = color + float(slot);
    }`;
const FRAGMENT = `#version 300 es
    precision mediump float;
    uniform sampler2D images[3];
    uniform Globals { vec4 globals; };
    in vec4 tint;
    out vec4 color;
    void main() {
        vec2 at = gl_PointCoord;
        color = tint * 0.2 + globals * 0.2;
        color += texture(images[0], at) * 0.2 + texture(images[1], at) * 0.3 + texture(images[2], at) * 0.4;
    }`;

/** A context with some objects of each kind. */
class Subject {
    constructor() {
        // Without the checks of checkAll(), which do not know about the calls that go around the filter.
        const gl = (this.gl = getContext.call(new OffscreenCanvas(16, 16), 'webgl2', { antialias: false }));
        const times = (count, create) => Array.from({ length: count }, (_, index) => create(index));
        this.textures = times(3, (index) => {
            const texture = gl.createTexture();
            gl.bindTexture(gl.TEXTURE_2D, texture);
            gl.texStorage2D(gl.TEXTURE_2D, 3, gl.RGBA8, 4, 4);
            for (let level = 0; level < 3; level++) {
                const pixels = new Uint8Array(64).map((_, i) => index * 50 + level * 20 + i);
                const size = 4 >> level;
                gl.texSubImage2D(gl.TEXTURE_2D, level, 0, 0, size, size, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
            }
            return texture;
        });
        this.samplers = times(2, (index) => {
            const sampler = gl.createSampler();
            gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, index ? gl.NEAREST_MIPMAP_NEAREST : gl.LINEAR);
            return sampler;
        });
        this.buffers = times(3, (index) => {
            const buffer = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
            const values = new Float32Array(256).map((_, i) => ((i * (index + 3)) % 17) / 8 - 1);
            gl.bufferData(gl.ARRAY_BUFFER, values, gl.STATIC_DRAW);
            return buffer;
        });
        this.indices = times(2, (index) => {
            const buffer = gl.createBuffer();
            gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, buffer);
            const values = new Uint16Array(32).map((_, i) => (i * (index + 1)) % 8);
            gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, values, gl.STATIC_DRAW);
            return buffer;
        });
        this.uniforms = times(2, (index) => {
            const buffer = gl.createBuffer();
            gl.bindBuffer(gl.UNIFORM_BUFFER, buffer);
            gl.bufferData(gl.UNIFORM_BUFFER, new Float32Array(256).fill(index * 0.5 + 0.2), gl.DYNAMIC_DRAW);
            return buffer;
        });
        this.arrays = times(2, () => gl.createVertexArray());
        this.arrays.push(null);
        this.programs = [];
        this.firsts = [];
        this.framebuffers = times(3, () => gl.createFramebuffer());
        // Everything fits together, so that many framebuffers are complete.
        this.renderbuffers = times(3, (index) => {
            const buffer = gl.createRenderbuffer();
            gl.bindRenderbuffer(gl.RENDERBUFFER, buffer);
            gl.renderbufferStorage(gl.RENDERBUFFER, index === 2 ? gl.DEPTH24_STENCIL8 : gl.RGBA8, 4, 4);
            return buffer;
        });
        this.layers = times(1, () => {
            const texture = gl.createTexture();
            gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
            gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 1, gl.RGBA8, 4, 4, 2);
            return texture;
        });
    }

    /**
     * The kinds 0 and 1 are the same. The others have other units, another buffer or a uniform that changes, of which 5
     * already has a value.
     */
    link(kind) {
        const { gl } = this;
        const program = gl.createProgram();
        const source =
            kind === 3 ? VERTEX
            : kind === 5 ? VERTEX.replace('uniform uint', 'uniform int')
            : VERTEX.replace(/uniform uint first;/, '').replace('float(first)', '0.0');
        for (const [type, text] of [[gl.VERTEX_SHADER, source], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
            const shader = gl.createShader(type);
            gl.shaderSource(shader, text);
            gl.compileShader(shader);
            gl.attachShader(program, shader);
            gl.deleteShader(shader);
        }
        gl.linkProgram(program);
        gl.useProgram(program);
        [0, 1, 2].forEach((index) => {
            const unit = kind === 2 ? 2 - index : index;
            gl.uniform1i(gl.getUniformLocation(program, `images[${index}]`), unit);
        });
        gl.uniformBlockBinding(program, gl.getUniformBlockIndex(program, 'Globals'), kind === 4 ? 1 : 0);
        this.programs.push(program);
        const first = gl.getUniformLocation(program, 'first');
        if (kind === 5) {
            first.isSigned = true;
            gl.uniform1i(first, 1);
        }
        this.firsts.push(first);
    }

    /** The same for the same object of another context. */
    plain(value) {
        if (value === null || typeof value !== 'object') return value;
        if (ArrayBuffer.isView(value) || Array.isArray(value)) return [...value].join();
        const lists = [
            'textures', 'samplers', 'buffers', 'indices', 'uniforms', 'arrays', 'programs', 'firsts', 'framebuffers',
            'renderbuffers', 'layers',
        ];
        const list = lists.find((list) => this[list].includes(value));
        return list ? `${list}[${this[list].indexOf(value)}]` : 'unknown';
    }

    /** What is bound to draw and to read, and what is attached to all framebuffers. */
    attachments() {
        const { gl } = this;
        const read = gl.getParameter(gl.READ_FRAMEBUFFER_BINDING);
        const bound = [gl.getParameter(gl.DRAW_FRAMEBUFFER_BINDING), read].map((value) => this.plain(value));
        const attached = this.framebuffers.map((framebuffer) => {
            gl.bindFramebuffer(gl.READ_FRAMEBUFFER, framebuffer);
            return [...COLORS, gl.DEPTH_ATTACHMENT, gl.STENCIL_ATTACHMENT].map((point) =>
                attachmentOf(gl, gl.READ_FRAMEBUFFER, point).map((value) => this.plain(value)));
        });
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, read);
        return [bound, attached];
    }

    /** Everything a call can depend on. */
    state(call) {
        const { gl } = this;
        const errors = gl.getError();
        if (CLEARS.includes(call)) return JSON.stringify([this.attachments(), errors]);
        const plain = (value) => this.plain(value);
        const get = (name) => plain(gl.getParameter(name));
        const active = gl.getParameter(gl.ACTIVE_TEXTURE);
        const units = [0, 1, 2, 3].map((unit) => {
            gl.activeTexture(gl.TEXTURE0 + unit);
            const level = (name) =>
                gl.getParameter(gl.TEXTURE_BINDING_2D) && gl.getTexParameter(gl.TEXTURE_2D, name);
            const levels = [gl.TEXTURE_BASE_LEVEL, gl.TEXTURE_MAX_LEVEL].map(level);
            return [get(gl.TEXTURE_BINDING_2D), get(gl.SAMPLER_BINDING), ...levels];
        });
        gl.activeTexture(active);
        const program = gl.getParameter(gl.CURRENT_PROGRAM);
        return JSON.stringify([
            [
                gl.ARRAY_BUFFER_BINDING, gl.ELEMENT_ARRAY_BUFFER_BINDING, gl.UNIFORM_BUFFER_BINDING, gl.BLEND,
                gl.SCISSOR_TEST, gl.CULL_FACE, gl.BLEND_EQUATION_RGB, gl.BLEND_EQUATION_ALPHA, gl.COLOR_WRITEMASK,
                gl.VERTEX_ARRAY_BINDING,
            ].map(get),
            // The filter delays it until something depends on it.
            !DRAWS.includes(call) && active,
            this.attachments(),
            units,
            [0, 1].map((index) =>
                [gl.UNIFORM_BUFFER_BINDING, gl.UNIFORM_BUFFER_START, gl.UNIFORM_BUFFER_SIZE].map((name) =>
                    plain(gl.getIndexedParameter(name, index)))),
            // These as well.
            call !== 'copyTexSubImage2D' && [0, 1, 2].map((index) => [
                ...[
                    gl.VERTEX_ATTRIB_ARRAY_ENABLED, gl.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, gl.VERTEX_ATTRIB_ARRAY_SIZE,
                    gl.VERTEX_ATTRIB_ARRAY_TYPE, gl.VERTEX_ATTRIB_ARRAY_NORMALIZED, gl.VERTEX_ATTRIB_ARRAY_INTEGER,
                    gl.VERTEX_ATTRIB_ARRAY_STRIDE, gl.VERTEX_ATTRIB_ARRAY_DIVISOR,
                ].map((name) => plain(gl.getVertexAttrib(index, name))),
                gl.getVertexAttribOffset(index, gl.VERTEX_ATTRIB_ARRAY_POINTER),
            ]),
            program && describe(gl, program),
            errors,
        ]);
    }

    pixels() {
        const { gl } = this;
        const { getParameter, bindFramebuffer, readPixels } = GL.prototype;
        const pixels = new Uint8Array(1024);
        const framebuffer = getParameter.call(gl, gl.READ_FRAMEBUFFER_BINDING);
        bindFramebuffer.call(gl, gl.READ_FRAMEBUFFER, null);
        readPixels.call(gl, 0, 0, 16, 16, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
        bindFramebuffer.call(gl, gl.READ_FRAMEBUFFER, framebuffer);
        return pixels.join();
    }
}

/** Two identical programs whose 'first' uniforms are both set to 1. The filter keeps the first program in use. */
function substituteProgram(install) {
    const subject = new Subject();
    const { gl } = subject;
    const calls = count(gl);
    const base = Object.getPrototypeOf(gl);
    install(gl);
    subject.link(5);
    subject.link(5);
    const [twin, requested] = subject.programs;
    gl.useProgram(null);
    gl.useProgram(twin);
    gl.useProgram(requested);
    if (!calls.useProgram || GL.prototype.getParameter.call(gl, gl.CURRENT_PROGRAM) !== twin) {
        throw new Error('no substitution');
    }
    return { gl, calls, base, twin, requested, location: subject.firsts[1] };
}

/** Both uninstall and a new installation must leave the requested program in use, even after a flush. */
export function checkProgramAfterFilter(install, change) {
    for (const flush of [false, true]) {
        const { gl, requested, location } = substituteProgram(install);
        if (flush) gl.flush();
        change(gl);
        if (gl.getParameter(gl.CURRENT_PROGRAM) !== requested) throw new Error('the twin is still in use');
        gl.uniform1i(location, 2);
        if (gl.getUniform(requested, location) !== 2 || gl.getError() !== gl.NO_ERROR) {
            throw new Error('could not change the uniform of the requested program');
        }
    }
}

/** Another user can go around the filter after a flush. A lost context can no longer use either program. */
export function checkProgramLeftAlone(install, uninstall) {
    for (const change of ['switch', 'delete', 'loss']) {
        const { gl, calls, base, twin, requested } = substituteProgram(install);
        gl.flush();
        if (change === 'switch') {
            GL.prototype.useProgram.call(gl, null);
        } else if (change === 'delete') {
            GL.prototype.deleteProgram.call(gl, requested);
            if (gl.isProgram(requested)) throw new Error('the program was not deleted');
        } else {
            const extension = gl.getExtension('WEBGL_lose_context');
            if (!extension) throw new Error('WEBGL_lose_context is missing');
            extension.loseContext();
            if (!gl.isContextLost()) throw new Error('the context was not lost');
        }
        // On a lost context a stray call would have no visible effect.
        const before = calls.useProgram;
        uninstall(gl);
        if (Object.getPrototypeOf(gl) !== base) throw new Error(`${change}: filter still installed`);
        if (calls.useProgram !== before) throw new Error(`${change}: unexpected useProgram`);
        if (change === 'loss') continue;
        const expected = change === 'switch' ? null : twin;
        if (gl.getParameter(gl.CURRENT_PROGRAM) !== expected || gl.getError() !== gl.NO_ERROR) {
            throw new Error(`${change}: program state changed`);
        }
    }
}

/**
 * Makes the same random calls with an ordinary context and one with the filter, and compares their states whenever that
 * can make a difference. Returns how often a texture was bound and how many of these calls reached the browser with the
 * filter, then the same for everything that changes attachments. With `onFramebuffers`, most calls are about those.
 */
export function compareRandomCalls(
    { install, uninstall, beginSubmission, endSubmission }, seed, steps, onFramebuffers,
) {
    const random = (count) => {
        seed = (Math.imul(seed, 0x5bd1e995) + 0x3c6ef35f) >>> 0;
        return ((seed ^ (seed >>> 15)) >>> 0) % count;
    };
    const [reference, subject] = [new Subject(), new Subject()];
    const arrived = count(subject.gl);
    let bindings = 0, attachments = 0;
    const history = [];
    install(subject.gl);
    const both = (action) => [reference, subject].map(action);
    const call = (name, ...values) => {
        // A call that fails twice may only be made once.
        const isCompared = [...DRAWS, ...UPLOADS, ...CLEARS, 'flush'].includes(name);
        if (name === 'bindTexture') bindings++;
        if (['framebufferTexture2D', 'framebufferRenderbuffer'].includes(name)) attachments++;
        const known = (subject) => values.map((value) => (typeof value === 'function' ? value(subject) : value));
        if (isCompared) both((subject) => GL.prototype.getError.call(subject.gl));
        history.push(`${name}(${known(reference).map((value) => reference.plain(value)).join(', ')})`);
        both((subject) => subject.gl[name](...known(subject)));
    };
    const compare = (call) => {
        // Looking at the state must not change what the filter knows, so this goes around it.
        const states = both((subject) => {
            const prototype = Object.getPrototypeOf(subject.gl);
            Object.setPrototypeOf(subject.gl, GL.prototype);
            const state = subject.state(call);
            Object.setPrototypeOf(subject.gl, prototype);
            return state;
        });
        if (states[0] !== states[1]) {
            throw new Error([...history.slice(-60), states[1], 'instead of', states[0]].join('\n'));
        }
    };
    for (const kind of [0, 1, 2, 3, 4, 5, 5]) both((subject) => subject.link(kind));

    const { gl } = reference;
    const of = (list) => {
        const index = random(reference[list].length + 1);
        const nothing = random(2) ? null : undefined;
        return (subject) => subject[list][index] ?? nothing;
    };
    const some = (list) => {
        const index = random(reference[list].length);
        return (subject) => subject[list][index];
    };
    const program = () => random(reference.programs.length);
    let current = null;
    const use = (index) => {
        current = index;
        call('useProgram', (subject) => subject.programs[index]);
    };
    const draw = () => {
        if (current !== null) {
            const first = random(3);
            const name = reference.firsts[current]?.isSigned ? 'uniform1i' : 'uniform1ui';
            call(name, (subject) => subject.firsts[current], first);
        }
        // Nothing is read from textures that may be incomplete, and every program needs its uniform buffer.
        if (random(2)) call('drawElementsInstanced', gl.POINTS, 3, gl.UNSIGNED_SHORT, random(4) * 2, 1);
        else call('drawArrays', gl.POINTS, random(4), 3);
        compare('drawArrays');
    };
    const target = () => [gl.DRAW_FRAMEBUFFER, gl.DRAW_FRAMEBUFFER, gl.READ_FRAMEBUFFER, gl.FRAMEBUFFER][random(4)];
    const points = [...COLORS, gl.DEPTH_ATTACHMENT, gl.STENCIL_ATTACHMENT, gl.DEPTH_STENCIL_ATTACHMENT];
    const isColor = (point) => COLORS.includes(point);
    const attach = () => {
        // Mostly the first one, which makes a complete framebuffer.
        const point = random(2) ? COLORS[0] : points[random(points.length)];
        const kind = random(4);
        if (kind === 0) call('framebufferRenderbuffer', target(), point, gl.RENDERBUFFER, (subject) =>
            subject.renderbuffers[isColor(point) ? 0 : 2]);
        else call('framebufferTexture2D', target(), point, gl.TEXTURE_2D, some('textures'), kind === 1 ? 1 : 0);
    };
    const detach = () => {
        const [where, point, nothing] = [target(), points[random(points.length)], random(2) ? null : undefined];
        if (random(2)) call('framebufferRenderbuffer', where, point, gl.RENDERBUFFER, nothing);
        else call('framebufferTexture2D', where, point, gl.TEXTURE_2D, nothing, 0);
    };
    /** What wgpu does before a pass. */
    const beginPass = () => {
        call('bindFramebuffer', gl.DRAW_FRAMEBUFFER, some('framebuffers'));
        for (const point of [gl.DEPTH_STENCIL_ATTACHMENT, ...COLORS]) {
            call('framebufferRenderbuffer', gl.DRAW_FRAMEBUFFER, point, gl.RENDERBUFFER, undefined);
            call('framebufferTexture2D', gl.DRAW_FRAMEBUFFER, point, gl.TEXTURE_2D, undefined, 0);
        }
        call('framebufferTexture2D', gl.DRAW_FRAMEBUFFER, COLORS[0], gl.TEXTURE_2D, some('textures'), 0);
        call('clearBufferfv', gl.COLOR, 0, [random(2), random(2), 0, 1]);
        compare('clearBufferfv');
    };
    const attachLayer = () =>
        call('framebufferTextureLayer', target(), points[random(points.length)], of('layers'), 0, random(2));
    const clear = () => {
        call('clearBufferfv', gl.COLOR, 0, [random(2), 0, random(2), 1]);
        compare('clearBufferfv');
    };
    const bind = () => call('bindFramebuffer', target(), some('framebuffers'));
    const blend = () => call(random(2) ? 'enable' : 'disable', gl.BLEND);
    const common = onFramebuffers ? [
        beginPass, attach, attach, attach, detach, detach, detach, detach, attachLayer, bind, bind, bind, clear, blend, draw,
        () => call('bindFramebuffer', target(), null),
    ] : [
        () => use(program()),
        () => call('activeTexture', gl.TEXTURE0 + random(4)),
        () => call('activeTexture', gl.TEXTURE0 + random(4)),
        () => call('bindTexture', gl.TEXTURE_2D, of('textures')),
        () => call('bindTexture', gl.TEXTURE_2D, of('textures')),
        () => call('texParameteri', gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, random(3)),
        () => call('texParameteri', gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, 1 + random(2)),
        () => call('bindSampler', random(4), of('samplers')),
        () => call('bindBuffer', gl.ARRAY_BUFFER, of('buffers')),
        () => call('bindBuffer', gl.ELEMENT_ARRAY_BUFFER, of('indices')),
        () => call('bindBuffer', gl.UNIFORM_BUFFER, of('uniforms')),
        () => call('bindBufferRange', gl.UNIFORM_BUFFER, random(2), some('uniforms'), random(2) * 256, 256),
        () => call('enableVertexAttribArray', random(3)),
        () => call('enableVertexAttribArray', random(3)),
        () => call('disableVertexAttribArray', random(3)),
        () => call('vertexAttribPointer', random(2), 2 + random(2), gl.FLOAT, random(2) === 1, 8 + random(2) * 8, random(2) * 4),
        () => call('vertexAttribPointer', random(2), 4, gl.UNSIGNED_BYTE, true, 8, random(2) * 4),
        () => call('vertexAttribIPointer', 2, 1, random(2) ? gl.UNSIGNED_BYTE : gl.UNSIGNED_INT, 8, 0),
        () => call('vertexAttribDivisor', random(3), random(2)),
        () => call(random(2) ? 'enable' : 'disable', [gl.BLEND, gl.SCISSOR_TEST, gl.CULL_FACE][random(3)]),
        () => call('blendEquation', random(2) ? gl.FUNC_ADD : gl.MAX),
        () => call('blendEquationSeparate', random(2) ? gl.FUNC_ADD : gl.MAX, random(2) ? gl.FUNC_ADD : gl.MAX),
        () => call('blendFunc', gl.ONE, random(2) ? gl.ONE : gl.ZERO),
        () => call('colorMask', random(2) === 1, true, random(2) === 1, true),
        draw,
        draw,
        draw,
        beginPass,
        attach,
        attach,
        detach,
        detach,
        () => call('bindFramebuffer', target(), of('framebuffers')),
        () => call('bindFramebuffer', target(), null),
        () => {
            call('copyTexSubImage2D', gl.TEXTURE_2D, 0, random(2), 0, 0, 0, 2, 2);
            compare('copyTexSubImage2D');
        },
        () => {
            call('blitFramebuffer', 0, 0, 4, 4, 0, 0, 4, 4, gl.COLOR_BUFFER_BIT, gl.NEAREST);
            compare('blitFramebuffer');
        },
    ];
    const rare = [
        attachLayer,
        () => call('invalidateFramebuffer', gl.DRAW_FRAMEBUFFER, [COLORS[0]]),
        () => {
            // A second installation starts over, and without one nothing changes.
            const [removes, installs] = [random(2), random(4)];
            history.push(`uninstall: ${removes}, install: ${installs}`);
            if (removes) uninstall(subject.gl);
            if (installs) install(subject.gl);
        },
        () => call('bindVertexArray', some('arrays')),
        () => call('bindBufferBase', gl.UNIFORM_BUFFER, random(2), some('uniforms')),
        () => call('texParameterf', gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, random(3)),
        () => {
            call('texSubImage2D', gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4).fill(random(256)));
            compare('texSubImage2D');
        },
        // The next one takes its place.
        () => {
            const kinds = {
                textures: 'Texture', samplers: 'Sampler', buffers: 'Buffer', indices: 'Buffer',
                framebuffers: 'Framebuffer', renderbuffers: 'Renderbuffer',
            };
            const [list, kind] = Object.entries(kinds)[random(6)];
            const index = random(reference[list].length);
            call(`delete${kind}`, (subject) => subject[list][index]);
            both((subject) => (subject[list][index] = subject.gl[`create${kind}`]()));
        },
        () => {
            const index = program();
            if (index === current || reference.programs.length < 4) return;
            call('deleteProgram', (subject) => subject.programs[index]);
            both((subject) => {
                subject.programs.splice(index, 1);
                subject.firsts.splice(index, 1);
            });
            if (current !== null && current > index) current--;
        },
    ];
    /** What may only happen between submissions. */
    const outside = [
        () => {
            const kind = random(6);
            history.push(`link(${kind})`);
            if (reference.programs.length < 10) both((subject) => subject.link(kind));
            current = reference.programs.length - 1;
        },
        // Code that knows nothing of the filter.
        () => {
            const [unit, texture] = [random(4), random(3)];
            history.push(`others bind textures[${texture}] to unit ${unit}`);
            both(({ gl, textures }) => {
                GL.prototype.activeTexture.call(gl, gl.TEXTURE0 + unit);
                GL.prototype.bindTexture.call(gl, gl.TEXTURE_2D, textures[texture]);
                GL.prototype.disable.call(gl, gl.BLEND);
                GL.prototype.bindSampler.call(gl, unit, null);
                GL.prototype.disableVertexAttribArray.call(gl, 0);
            });
        },
    ];
    /** Somebody else begins what looks like a submission, and then goes around the filter. */
    const pretend = () => {
        call('useProgram', null);
        call('bindFramebuffer', gl.FRAMEBUFFER, some('framebuffers'));
        for (let count = random(10); count > 0; count--) common[random(common.length)]();
        detach();
        const texture = random(3);
        history.push(`others attach textures[${texture}] to all framebuffers`);
        both(({ gl, textures, framebuffers }) => {
            const { bindFramebuffer, framebufferTexture2D, enable } = GL.prototype;
            for (const framebuffer of framebuffers) {
                bindFramebuffer.call(gl, gl.FRAMEBUFFER, framebuffer);
                for (const point of COLORS) {
                    framebufferTexture2D.call(gl, gl.FRAMEBUFFER, point, gl.TEXTURE_2D, textures[texture], 0);
                }
            }
            enable.call(gl, gl.BLEND);
        });
    };
    let hasEnded = true, isMarked = false;
    for (let step = 0; step < steps; ) {
        for (let count = random(4); hasEnded && count > 0; count--) {
            const all = [...outside, ...rare, ...common];
            const action = all[random(2) ? random(outside.length) : random(all.length)];
            action();
        }
        if (hasEnded && random(4) === 0) pretend();
        if (hasEnded) {
            isMarked = random(4) > 0;
            if (isMarked) {
                history.push('a submission begins');
                beginSubmission(subject.gl);
            }
        }
        current = null;
        call('useProgram', null);
        call('bindFramebuffer', gl.FRAMEBUFFER, null);
        for (let count = random(60); count > 0; count--, step++) {
            const action = random(20) ? common[random(common.length)] : rare[random(rare.length)];
            action();
        }
        // Several command buffers can follow each other.
        hasEnded = random(4) > 0;
        if (hasEnded) {
            call('flush');
            compare('flush');
            if (isMarked) endSubmission(subject.gl);
        }
        const [expected, actual] = both((subject) => subject.pixels());
        if (expected !== actual) throw new Error([...history.slice(-60), 'other pixels'].join('\n'));
    }
    return [
        bindings, arrived.bindTexture,
        attachments, arrived.framebufferTexture2D + arrived.framebufferRenderbuffer,
    ];
}
