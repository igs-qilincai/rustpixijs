// Drops the WebGL2 calls that change nothing.
//
// wgpu sets the state for every draw call without comparing it to the previous one. Browsers check each of these calls,
// which can take longer than drawing. Here the most frequent ones are compared with a record of the state. All others
// are passed on.
//
// The record only covers a submission of wgpu, which begins with useProgram(null) and ends with flush(). Nobody else
// can use the context in between. Any call that is not known to be harmless clears the record.
//
// wgpu also calls useProgram(null) before each further command buffer, of which every pass is one. Only between
// beginSubmission() and endSubmission() is it certain that this is still the same submission. Otherwise it may be a new
// one, and the record is cleared.

const FILTERED = Symbol.for('rpixi.webgl.filter');
const LEVELS = Symbol('levels');
const BUILD = Symbol('build');
const UNIFORM = Symbol('uniform');
const POINTS = Symbol('points');
const SUBMITTING = Symbol.for('rpixi.webgl.submitting');
const RELEASE = Symbol.for('rpixi.webgl.release');

const TEXTURE0 = 0x84c0;
const TEXTURE_2D = 0x0de1;
const TEXTURE_BASE_LEVEL = 0x813c;
const TEXTURE_MAX_LEVEL = 0x813d;
const ARRAY_BUFFER = 0x8892;
const ELEMENT_ARRAY_BUFFER = 0x8893;
const UNIFORM_BUFFER = 0x8a11;
const MAX_COMBINED_TEXTURE_IMAGE_UNITS = 0x8b4d;
const MAX_VERTEX_ATTRIBS = 0x8869;
const MAX_COLOR_ATTACHMENTS = 0x8cdf;
const READ_FRAMEBUFFER = 0x8ca8;
const DRAW_FRAMEBUFFER = 0x8ca9;
const RENDERBUFFER = 0x8d41;
const COLOR_ATTACHMENT0 = 0x8ce0;
const DEPTH_ATTACHMENT = 0x8d00;
const STENCIL_ATTACHMENT = 0x8d20;
const DEPTH_STENCIL_ATTACHMENT = 0x821a;

const DRAWS = ['drawArrays', 'drawArraysInstanced', 'drawElements', 'drawElementsInstanced', 'drawRangeElements'];

/** Calls that neither change what is recorded nor depend on what is delayed. */
const HARMLESS = [
    'blendColor', 'blendFunc', 'blendFuncSeparate', 'blitFramebuffer', 'clear', 'clearBufferfi',
    'clearBufferfv', 'clearBufferiv', 'clearBufferuiv', 'clearDepth', 'clearStencil', 'cullFace', 'depthFunc',
    'depthMask', 'depthRange', 'drawBuffers', 'frontFace', 'invalidateFramebuffer', 'polygonOffset', 'readBuffer',
    'scissor', 'stencilFuncSeparate', 'stencilMask', 'stencilMaskSeparate', 'stencilOpSeparate', 'viewport',
];

/** Changes whenever a record is cleared. Tells whether what is known about an object belongs to the current one. */
let generation = 0;

/** Filters the calls of a context until uninstall() is called. Starts over if it already did. */
export function install(gl) {
    uninstall(gl);
    const base = Object.getPrototypeOf(gl);
    const unitCount = base.getParameter.call(gl, MAX_COMBINED_TEXTURE_IMAGE_UNITS);
    // They are the bits of a number.
    const attributeCount = Math.min(base.getParameter.call(gl, MAX_VERTEX_ATTRIBS), 32);
    // The last bit is for depth and stencil.
    const colorCount = Math.min(base.getParameter.call(gl, MAX_COLOR_ATTACHMENTS), 31);

    // The record. What is undefined is not known.
    let isRecording = false;
    let isSubmitting = false;
    let program, arrayBuffer, elementBuffer, uniformBuffer, colorEquation, alphaEquation, writeMask;
    const textures = new Array(unitCount).fill(undefined);
    const levels = new Array(unitCount).fill(undefined);
    const samplers = new Array(unitCount).fill(undefined);
    const capabilities = new Map();
    const uniformRanges = new Map();
    const attributes = Array.from({ length: attributeCount }, () => ({
        buffer: undefined, size: 0, type: 0, kind: 0, stride: 0, offset: 0, divisor: undefined,
    }));

    // wgpu detaches everything from its framebuffer before every pass. Only what is known to be empty is recorded, because
    // nothing but attaching changes that: deleting a texture at most empties a point. Views with several layers (multiview)
    // would be attached through an extension, which is not seen here; wgpu rejects them while its limit for WebGL2 is 0.
    let drawPoints, readPoints;
    const pointsOf = (framebuffer) => {
        const points = (framebuffer[POINTS] ??= { generation: undefined, empty: 0 });
        if (points.generation !== generation) {
            points.generation = generation;
            points.empty = 0;
        }
        return points;
    };
    /** Returns whether the call has to be made. */
    const changeAttachment = (target, attachment, isAttached, isValid) => {
        if (!isRecording) return true;
        const points = target === READ_FRAMEBUFFER ? readPoints : drawPoints;
        if (points === undefined) {
            // It can be a framebuffer that is recorded.
            if (isAttached) clearRecord();
            return true;
        }
        const index = attachment - COLOR_ATTACHMENT0;
        const isDepth = attachment === DEPTH_ATTACHMENT || attachment === STENCIL_ATTACHMENT;
        const bit =
            index >= 0 && index < colorCount ? 1 << index
            : isDepth || attachment === DEPTH_STENCIL_ATTACHMENT ? 1 << 31
            : 0;
        if (isAttached) points.empty &= ~bit;
        else if (points.empty & bit) return false;
        // Detaching one of depth and stencil leaves the other.
        else if (isValid && !isDepth) points.empty |= bit;
        return true;
    };

    // Calls that are delayed until something depends on them, because another one often follows that undoes them.
    let unit, nextUnit;
    /** The attributes that are known to be enabled or disabled, and those that are enabled. */
    let knownAttributes = 0, enabledAttributes = 0;
    let changedAttributes = 0, nextAttributes = 0;

    const setUnit = () => {
        if (unit === nextUnit) return;
        unit = nextUnit;
        base.activeTexture.call(gl, TEXTURE0 + unit);
    };
    const setAttributes = () => {
        let changes = changedAttributes & (~knownAttributes | (enabledAttributes ^ nextAttributes));
        knownAttributes |= changedAttributes;
        enabledAttributes = (enabledAttributes & ~changedAttributes) | (nextAttributes & changedAttributes);
        changedAttributes = 0;
        while (changes !== 0) {
            const index = 31 - Math.clz32(changes);
            changes ^= 1 << index;
            if (enabledAttributes & (1 << index)) base.enableVertexAttribArray.call(gl, index);
            else base.disableVertexAttribArray.call(gl, index);
        }
    };
    const clearRecord = () => {
        setUnit();
        setAttributes();
        program = arrayBuffer = elementBuffer = uniformBuffer = undefined;
        colorEquation = alphaEquation = writeMask = unit = nextUnit = undefined;
        knownAttributes = 0;
        textures.fill(undefined);
        levels.fill(undefined);
        samplers.fill(undefined);
        capabilities.clear();
        uniformRanges.clear();
        for (const attribute of attributes) attribute.buffer = attribute.divisor = undefined;
        drawPoints = readPoints = undefined;
        generation++;
    };

    const levelsOf = (texture) => {
        const record = (texture[LEVELS] ??= { generation: undefined, base: undefined, max: undefined });
        if (record.generation !== generation) {
            record.generation = generation;
            record.base = record.max = undefined;
        }
        return record;
    };
    /** Returns whether the pointer has to be set. */
    const changePointer = (index, size, type, kind, stride, offset) => {
        if (!isRecording || index >= attributeCount) return true;
        const attribute = attributes[index];
        if (
            arrayBuffer !== undefined && attribute.buffer === arrayBuffer && attribute.offset === offset &&
            attribute.stride === stride && attribute.size === size && attribute.type === type && attribute.kind === kind
        ) {
            return false;
        }
        attribute.buffer = arrayBuffer;
        attribute.size = size;
        attribute.type = type;
        attribute.kind = kind;
        attribute.stride = stride;
        attribute.offset = offset;
        return true;
    };
    const setCapability = (capability, value) => {
        if (!isRecording) return true;
        if (capabilities.get(capability) === value) return false;
        capabilities.set(capability, value);
        return true;
    };

    // wgpu links a program for each pipeline, even if they only differ in the blend mode. Switching between programs
    // can take longer than drawing, so those that were built in the same way are replaced by one of them. Programs
    // with uniforms that can still change are not: wgpu sets those of textures right after linking and never again.
    /** By everything that was done to them. */
    const groups = new Map();
    /** `undefined` if the filter was not there all the time. */
    const buildOf = (program) => (program[BUILD]?.groups === groups ? program[BUILD] : undefined);
    /** The program that was asked for last, if another one is in use instead. */
    let replaced;
    const addStep = (changed, step) => {
        if (replaced !== undefined) {
            // The two may no longer be the same.
            program = replaced;
            replaced = undefined;
            base.useProgram.call(gl, program);
        }
        const build = buildOf(changed);
        if (build === undefined || build.openUniforms === Infinity) return;
        if (build.twins !== undefined) {
            build.twins.splice(build.twins.indexOf(changed), 1);
            if (build.twins.length === 0) groups.delete(build.steps);
            build.twins = undefined;
        }
        build.steps += `${step}\n`;
    };
    const firstTwin = (program) => {
        const build = buildOf(program);
        if (build === undefined || build.openUniforms > 0) return program;
        if (build.twins === undefined) {
            const group = groups.get(build.steps) ?? { steps: build.steps, twins: [] };
            groups.set(group.steps, group);
            // Keeps the text only once.
            build.steps = group.steps;
            build.twins = group.twins;
            build.twins.push(program);
        }
        return build.twins[0];
    };

    // WebAssembly passes `undefined` instead of `null`.
    const filter = {
        useProgram(next = null) {
            replaced = undefined;
            if (next === null) {
                if (isRecording && isSubmitting) {
                    if (program === null) return;
                    program = null;
                } else {
                    clearRecord();
                    isRecording = true;
                }
            } else if (isRecording) {
                const twin = firstTwin(next);
                if (twin !== next) replaced = next;
                if (twin === program) return;
                program = next = twin;
            }
            base.useProgram.call(gl, next);
        },
        flush() {
            clearRecord();
            isRecording = false;
            base.flush.call(gl);
        },

        bindFramebuffer(target, framebuffer = null) {
            if (isRecording) {
                const points = framebuffer === null ? undefined : pointsOf(framebuffer);
                if (target !== READ_FRAMEBUFFER) drawPoints = points;
                if (target !== DRAW_FRAMEBUFFER) readPoints = points;
            }
            base.bindFramebuffer.call(gl, target, framebuffer);
        },
        framebufferTexture2D(target, attachment, textureTarget, texture = null, level) {
            if (changeAttachment(target, attachment, texture !== null, textureTarget === TEXTURE_2D)) {
                base.framebufferTexture2D.call(gl, target, attachment, textureTarget, texture, level);
            }
        },
        framebufferRenderbuffer(target, attachment, bufferTarget, buffer = null) {
            if (changeAttachment(target, attachment, buffer !== null, bufferTarget === RENDERBUFFER)) {
                base.framebufferRenderbuffer.call(gl, target, attachment, bufferTarget, buffer);
            }
        },

        activeTexture(texture) {
            const index = texture - TEXTURE0;
            if (isRecording && index < unitCount) nextUnit = index;
            else base.activeTexture.call(gl, texture);
        },
        bindTexture(target, texture = null) {
            if (target === TEXTURE_2D && nextUnit !== undefined) {
                if (textures[nextUnit] === texture) return;
                textures[nextUnit] = texture;
                levels[nextUnit] = texture === null ? undefined : levelsOf(texture);
            }
            setUnit();
            base.bindTexture.call(gl, target, texture);
        },
        texParameteri(target, name, value) {
            if (target === TEXTURE_2D) {
                const record = nextUnit === undefined ? undefined : levels[nextUnit];
                // It can be a texture that is recorded for another unit.
                if (record === undefined) clearRecord();
                else if (name === TEXTURE_BASE_LEVEL) {
                    if (record.base === value) return;
                    record.base = value;
                } else if (name === TEXTURE_MAX_LEVEL) {
                    if (record.max === value) return;
                    record.max = value;
                }
            }
            setUnit();
            base.texParameteri.call(gl, target, name, value);
        },
        /** Only changes what is in the texture of the active unit. */
        copyTexSubImage2D(target, level, x, y, left, top, width, height) {
            setUnit();
            base.copyTexSubImage2D.call(gl, target, level, x, y, left, top, width, height);
        },
        bindSampler(index, sampler = null) {
            if (isRecording && index < unitCount) {
                if (samplers[index] === sampler) return;
                samplers[index] = sampler;
            }
            base.bindSampler.call(gl, index, sampler);
        },

        bindBuffer(target, buffer = null) {
            if (isRecording) {
                if (target === ARRAY_BUFFER) {
                    if (arrayBuffer === buffer) return;
                    arrayBuffer = buffer;
                } else if (target === ELEMENT_ARRAY_BUFFER) {
                    if (elementBuffer === buffer) return;
                    elementBuffer = buffer;
                } else if (target === UNIFORM_BUFFER) uniformBuffer = buffer;
            }
            base.bindBuffer.call(gl, target, buffer);
        },
        bindBufferRange(target, index, buffer, offset, size) {
            if (isRecording && target === UNIFORM_BUFFER) {
                const range = uniformRanges.get(index);
                // This also changes what bindBuffer does.
                const isBound = uniformBuffer === buffer;
                uniformBuffer = buffer;
                if (range === undefined) uniformRanges.set(index, { buffer, offset, size });
                else {
                    if (isBound && range.buffer === buffer && range.offset === offset && range.size === size) return;
                    range.buffer = buffer;
                    range.offset = offset;
                    range.size = size;
                }
            }
            base.bindBufferRange.call(gl, target, index, buffer, offset, size);
        },

        enableVertexAttribArray(index) {
            if (isRecording && index < attributeCount) {
                changedAttributes |= 1 << index;
                nextAttributes |= 1 << index;
            } else base.enableVertexAttribArray.call(gl, index);
        },
        disableVertexAttribArray(index) {
            if (isRecording && index < attributeCount) {
                changedAttributes |= 1 << index;
                nextAttributes &= ~(1 << index);
            } else base.disableVertexAttribArray.call(gl, index);
        },
        vertexAttribPointer(index, size, type, normalized, stride, offset) {
            if (changePointer(index, size, type, normalized ? 1 : 0, stride, offset)) {
                base.vertexAttribPointer.call(gl, index, size, type, normalized, stride, offset);
            }
        },
        vertexAttribIPointer(index, size, type, stride, offset) {
            if (changePointer(index, size, type, 2, stride, offset)) {
                base.vertexAttribIPointer.call(gl, index, size, type, stride, offset);
            }
        },
        vertexAttribDivisor(index, divisor) {
            if (isRecording && index < attributeCount) {
                if (attributes[index].divisor === divisor) return;
                attributes[index].divisor = divisor;
            }
            base.vertexAttribDivisor.call(gl, index, divisor);
        },

        enable(capability) {
            if (setCapability(capability, true)) base.enable.call(gl, capability);
        },
        disable(capability) {
            if (setCapability(capability, false)) base.disable.call(gl, capability);
        },
        blendEquation(mode) {
            if (isRecording) {
                if (colorEquation === mode && alphaEquation === mode) return;
                colorEquation = alphaEquation = mode;
            }
            base.blendEquation.call(gl, mode);
        },
        blendEquationSeparate(color, alpha) {
            if (isRecording) {
                if (colorEquation === color && alphaEquation === alpha) return;
                colorEquation = color;
                alphaEquation = alpha;
            }
            base.blendEquationSeparate.call(gl, color, alpha);
        },
        colorMask(red, green, blue, alpha) {
            if (isRecording) {
                const mask = (red ? 1 : 0) | (green ? 2 : 0) | (blue ? 4 : 0) | (alpha ? 8 : 0);
                if (writeMask === mask) return;
                writeMask = mask;
            }
            base.colorMask.call(gl, red, green, blue, alpha);
        },

        // Every draw call sets the first instance, which most shaders do not read.
        uniform1ui(location, value) {
            if (location != null) base.uniform1ui.call(gl, location, value);
        },

        shaderSource(shader, source) {
            shader[BUILD] = source;
            base.shaderSource.call(gl, shader, source);
        },
        createProgram() {
            const program = base.createProgram.call(gl);
            if (program !== null) program[BUILD] = { groups, steps: '', openUniforms: 0, twins: undefined };
            return program;
        },
        attachShader(program, shader) {
            addStep(program, shader[BUILD]);
            base.attachShader.call(gl, program, shader);
        },
        bindAttribLocation(program, index, name) {
            addStep(program, `${name} at ${index}`);
            base.bindAttribLocation.call(gl, program, index, name);
        },
        transformFeedbackVaryings(program, names, mode) {
            addStep(program, `${mode}: ${names}`);
            base.transformFeedbackVaryings.call(gl, program, names, mode);
        },
        linkProgram(program) {
            addStep(program, 'link');
            base.linkProgram.call(gl, program);
        },
        uniformBlockBinding(program, block, binding) {
            addStep(program, `block ${block} = ${binding}`);
            base.uniformBlockBinding.call(gl, program, block, binding);
        },
        getUniformLocation(program, name) {
            const location = base.getUniformLocation.call(gl, program, name);
            const build = location === null ? undefined : buildOf(program);
            if (build !== undefined) {
                addStep(program, name);
                build.openUniforms++;
                location[UNIFORM] = { program, name, isOpen: true };
            }
            return location;
        },
        uniform1i(location, value) {
            const uniform = location?.[UNIFORM];
            if (uniform !== undefined) {
                const build = uniform.program[BUILD];
                if (uniform.isOpen && !isRecording) {
                    addStep(uniform.program, `${uniform.name} = ${value}`);
                    build.openUniforms--;
                    uniform.isOpen = false;
                } else if (build.openUniforms !== Infinity) {
                    addStep(uniform.program, 'changes');
                    build.openUniforms = Infinity;
                }
            }
            base.uniform1i.call(gl, location, value);
        },
        deleteProgram(program) {
            if (program != null) addStep(program, 'delete');
            base.deleteProgram.call(gl, program);
        },
    };
    for (const name of DRAWS) {
        const draw = base[name];
        filter[name] = (a, b, c, d, e, f) => {
            if (changedAttributes !== 0) setAttributes();
            draw.call(gl, a, b, c, d, e, f);
        };
    }
    for (const name in gl) {
        if (name in filter || HARMLESS.includes(name) || typeof gl[name] !== 'function') continue;
        const call = base[name];
        filter[name] = (...values) => {
            if (isRecording) clearRecord();
            return call.apply(gl, values);
        };
    }
    filter[FILTERED] = base;
    filter[RELEASE] = () => {
        // After uninstall, a uniform location of the requested program must still work. Somebody
        // else may already have switched programs or deleted it after a flush.
        if (replaced !== undefined && !base.isContextLost.call(gl) && base.isProgram.call(gl, replaced)) {
            const current = base.getParameter.call(gl, gl.CURRENT_PROGRAM);
            if (current === buildOf(replaced)?.twins?.[0]) base.useProgram.call(gl, replaced);
        }
        filter.flush();
    };
    filter[SUBMITTING] = (value) => {
        // Somebody else may have begun a record.
        if (isRecording) clearRecord();
        isRecording = false;
        isSubmitting = value;
    };
    Object.setPrototypeOf(gl, Object.setPrototypeOf(filter, base));
}

export function uninstall(gl) {
    const base = gl[FILTERED];
    if (base === undefined) return;
    // An older installation can only flush what was delayed.
    (gl[RELEASE] ?? gl.flush).call(gl);
    Object.setPrototypeOf(gl, base);
}

/** Until endSubmission() is called, nobody but wgpu uses the context, and only for one submission. */
export function beginSubmission(gl) {
    gl[SUBMITTING]?.(true);
}

export function endSubmission(gl) {
    gl[SUBMITTING]?.(false);
}
