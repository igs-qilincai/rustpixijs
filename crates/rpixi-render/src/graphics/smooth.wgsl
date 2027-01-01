// Ported from PixiJS v8.24.0 src/scene/graphics-smooth/shared/batcher/smoothShaderSource.ts
// (MIT, see THIRD_PARTY_NOTICES.md). Rust replaces the comments in capital letters.

struct Vertex {
    @location(0) aPrev: vec2f,
    @location(1) aPoint1: vec2f,
    @location(2) aPoint2: vec2f,
    @location(3) aNext: vec2f,
    @location(4) aTravel: f32,
    @location(5) aVertexJoint: f32,
    @location(6) aLineWidth: f32,
    @location(7) aStylePacked: f32,
    @location(8) aColor: vec4f,
    @location(9) aTextureId: u32,
    /* TEXTURE INPUTS */
}

struct Varying {
    @builtin(position) position: vec4f,
    @location(0) vLine1: vec4f,
    @location(1) vLine2: vec4f,
    @location(2) vArc: vec4f,
    @location(3) vType: f32,
    @location(4) vColor: vec4f,
    @location(5) vTextureCoord: vec2f,
    // Distance along the path, and the scale
    @location(6) vTravel: vec2f,
    @location(7) @interpolate(flat) vTextureId: u32,
}

const FILL: f32 = 1.0;
const BEVEL: f32 = 4.0;
const MITER: f32 = 8.0;
const ROUND: f32 = 12.0;
const JOINT_CAP_BUTT: f32 = 16.0;
const JOINT_CAP_SQUARE: f32 = 18.0;
const JOINT_CAP_ROUND: f32 = 20.0;
const FILL_EXPAND: f32 = 24.0;
const CAP_BUTT: f32 = 1.0;
const CAP_SQUARE: f32 = 2.0;
const CAP_ROUND: f32 = 3.0;
const MITER_LIMIT: f32 = 10.0;

fn doBisect(norm: vec2f, len: f32, norm2: vec2f, len2: f32, dy: f32, inner: f32) -> vec2f {
    var bisect = (norm + norm2) / 2.0;
    bisect = bisect / dot(norm, bisect);
    if (inner > 0.5) {
        if (len < len2) {
            if (abs(dy * (bisect.x * norm.y - bisect.y * norm.x)) > len) {
                return dy * norm;
            }
        } else {
            if (abs(dy * (bisect.x * norm2.y - bisect.y * norm2.x)) > len2) {
                return dy * norm;
            }
        }
    }
    return dy * bisect;
}

fn getScale(m: mat3x3f, scaleMode: f32) -> f32 {
    if (scaleMode > 0.5) {
        let d = (m * vec3f(1.0, 1.0, 0.0)).xy;
        return sqrt(dot(d, d) * 0.5);
    }
    return 1.0;
}

@vertex
fn vs_main(input: Vertex) -> Varying {
    var output: Varying;
    let worldMatrix = globalUniforms.uWorldTransformMatrix;

    let pointA = (worldMatrix * vec3f(input.aPoint1, 1.0)).xy;
    let pointB = (worldMatrix * vec3f(input.aPoint2, 1.0)).xy;

    let xBasis = pointB - pointA;
    let segLen = length(xBasis);
    let forward = xBasis / segLen;
    let norm = vec2f(forward.y, -forward.x);

    var jointType = floor(input.aVertexJoint / 16.0);
    var vertexNum = input.aVertexJoint - jointType * 16.0;

    var capType = floor(jointType / 32.0);
    jointType = jointType - capType * 32.0;

    let scaleMode = floor(input.aStylePacked);
    let alignmentVal = input.aStylePacked - scaleMode;

    let renderGroupScale = getScale(worldMatrix, scaleMode);
    var lineWidth = input.aLineWidth * renderGroupScale * 0.5;
    let avgScale = renderGroupScale;
    var lineAlignment = 2.0 * alignmentVal - 1.0;
    // number of render target pixels per world unit, AA is computed in render target pixels
    let resolution = abs(globalUniforms.uProjectionMatrix[0][0]) * globalUniforms.uResolution.x * 0.5;
    let expand = 1.0 / resolution;

    output.vTextureId = input.aTextureId;
    output.vTextureCoord = vec2f(0.0);
    output.vLine1 = vec4f(0.0, 10.0, 1.0, 0.0);
    output.vLine2 = vec4f(0.0, 10.0, 1.0, 0.0);
    output.vArc = vec4f(0.0);
    output.vType = 0.0;
    output.vTravel = vec2f(0.0);

    var pos = vec2f(0.0);

    if (capType == CAP_ROUND) {
        vertexNum += 4.0;
        jointType = JOINT_CAP_ROUND;
        capType = 0.0;
        lineAlignment = -lineAlignment;
    }

    if (jointType == FILL) {
        pos = pointA;
        output.vType = 0.0;
        output.vLine2 = vec4f(-2.0, -2.0, -2.0, 0.0);
    } else if (jointType >= FILL_EXPAND && jointType < FILL_EXPAND + 7.5) {
        let flags = jointType - FILL_EXPAND;
        let flag3 = floor(flags / 4.0);
        let flag2 = floor((flags - flag3 * 4.0) / 2.0);
        let flag1 = flags - flag3 * 4.0 - flag2 * 2.0;

        let prev = (worldMatrix * vec3f(input.aPrev, 1.0)).xy;

        if (vertexNum < 0.5) {
            pos = prev;
        } else if (vertexNum < 1.5) {
            pos = pointA;
        } else {
            pos = pointB;
        }
        let len2 = length(input.aNext);
        var bisect = (worldMatrix * vec3f(input.aNext, 0.0)).xy;
        if (len2 > 0.01) {
            bisect = normalize(bisect) * len2;
        }

        var n1 = normalize(vec2f(pointA.y - prev.y, -(pointA.x - prev.x)));
        var n2 = normalize(vec2f(pointB.y - pointA.y, -(pointB.x - pointA.x)));
        var n3 = normalize(vec2f(prev.y - pointB.y, -(prev.x - pointB.x)));

        if (n1.x * n2.y - n1.y * n2.x < 0.0) {
            n1 = -n1; n2 = -n2; n3 = -n3;
        }
        pos += bisect * expand;

        output.vLine1 = vec4f(16.0, 16.0, 16.0, -1.0);
        if (flag1 > 0.5) { output.vLine1.x = -dot(pos - prev, n1); }
        if (flag2 > 0.5) { output.vLine1.y = -dot(pos - pointA, n2); }
        if (flag3 > 0.5) { output.vLine1.z = -dot(pos - pointB, n3); }
        output.vLine1 = vec4f(output.vLine1.xyz * resolution, output.vLine1.w);
        output.vType = 2.0;
    } else if (jointType >= BEVEL) {
        var dy = lineWidth + expand;
        let shift = lineWidth * lineAlignment;
        var inner: f32 = 0.0;
        if (vertexNum >= 1.5) { dy = -dy; inner = 1.0; }

        var base: vec2f;
        var nextPt: vec2f;
        var flag: f32 = 0.0;
        var side2: f32 = 1.0;
        if (vertexNum < 0.5 || (vertexNum > 2.5 && vertexNum < 3.5)) {
            nextPt = (worldMatrix * vec3f(input.aPrev, 1.0)).xy;
            base = pointA;
            flag = jointType - floor(jointType / 2.0) * 2.0;
            side2 = -1.0;
        } else {
            nextPt = (worldMatrix * vec3f(input.aNext, 1.0)).xy;
            base = pointB;
            if (jointType >= MITER && jointType < MITER + 3.5) {
                flag = step(MITER + 1.5, jointType);
            }
        }
        let xBasis2 = nextPt - base;
        let len2 = length(xBasis2);
        var norm2 = vec2f(xBasis2.y, -xBasis2.x) / len2;
        let D = norm.x * norm2.y - norm.y * norm2.x;
        if (D < 0.0) { inner = 1.0 - inner; }
        norm2 *= side2;
        let collinear = step(0.0, dot(norm, norm2));

        output.vType = 0.0;
        var dy2: f32 = -1000.0;

        if (abs(D) < 0.01 && collinear < 0.5) {
            if (jointType >= ROUND && jointType < ROUND + 1.5) {
                jointType = JOINT_CAP_ROUND;
            }
        }

        output.vLine1 = vec4f(0.0, lineWidth, max(abs(norm.x), abs(norm.y)), min(abs(norm.x), abs(norm.y)));
        output.vLine2 = vec4f(0.0, lineWidth, max(abs(norm2.x), abs(norm2.y)), min(abs(norm2.x), abs(norm2.y)));

        if (vertexNum < 3.5) {
            if (abs(D) < 0.01 && collinear < 0.5) {
                pos = (shift + dy) * norm;
            } else {
                if (flag < 0.5 && inner < 0.5) {
                    pos = (shift + dy) * norm;
                } else {
                    pos = doBisect(norm, segLen, norm2, len2, shift + dy, inner);
                }
            }
            output.vLine2 = vec4f(output.vLine2.x, -1000.0, output.vLine2.z, output.vLine2.w);
            if (capType >= CAP_BUTT && capType < CAP_ROUND) {
                let extra = step(CAP_SQUARE, capType) * lineWidth;
                let back = -forward;
                if (vertexNum < 0.5 || vertexNum > 2.5) {
                    pos += back * (expand + extra);
                    dy2 = expand;
                } else {
                    dy2 = dot(pos + base - pointA, back) - extra;
                }
            }
            if (jointType >= JOINT_CAP_BUTT && jointType < JOINT_CAP_SQUARE + 0.5) {
                let extra = step(JOINT_CAP_SQUARE, jointType) * lineWidth;
                if (vertexNum < 0.5 || vertexNum > 2.5) {
                    output.vLine2 = vec4f(output.vLine2.x, dot(pos + base - pointB, forward) - extra, output.vLine2.z, output.vLine2.w);
                } else {
                    pos += forward * (expand + extra);
                    output.vLine2 = vec4f(output.vLine2.x, expand, output.vLine2.z, output.vLine2.w);
                    if (capType >= CAP_BUTT) {
                        dy2 -= expand + extra;
                    }
                }
            }
        } else if (jointType >= JOINT_CAP_ROUND && jointType < JOINT_CAP_ROUND + 1.5) {
            var baseShifted = base + shift * norm;
            if (inner > 0.5) { dy = -dy; inner = 0.0; }
            let d2 = abs(dy) * forward;
            if (vertexNum < 4.5) { dy = -dy; pos = dy * norm; }
            else if (vertexNum < 5.5) { pos = dy * norm; }
            else if (vertexNum < 6.5) { pos = dy * norm + d2; output.vArc = vec4f(abs(dy), output.vArc.y, output.vArc.z, output.vArc.w); }
            else { dy = -dy; pos = dy * norm + d2; output.vArc = vec4f(abs(dy), output.vArc.y, output.vArc.z, output.vArc.w); }
            output.vLine2 = vec4f(0.0, lineWidth * 2.0 + 10.0, 1.0, 0.0);
            output.vArc = vec4f(output.vArc.x, dy, 0.0, lineWidth);
            output.vType = 3.0;
            base = baseShifted;
        } else if (abs(D) < 0.01 && collinear < 0.5) {
            pos = dy * norm;
        } else {
            if (inner > 0.5) { dy = -dy; inner = 0.0; }
            let side = sign(dy);
            let norm3 = normalize(norm + norm2);

            if (jointType >= MITER && jointType < MITER + 3.5) {
                let farVertex = doBisect(norm, segLen, norm2, len2, shift + dy, 0.0);
                if (length(farVertex) > abs(shift + dy) * MITER_LIMIT) {
                    jointType = BEVEL;
                }
            }

            if (vertexNum < 4.5) {
                pos = doBisect(norm, segLen, norm2, len2, shift - dy, 1.0);
            } else if (vertexNum < 5.5) {
                pos = (shift + dy) * norm;
            } else if (vertexNum > 7.5) {
                pos = (shift + dy) * norm2;
            } else {
                if (jointType >= ROUND && jointType < ROUND + 1.5) {
                    pos = doBisect(norm, segLen, norm2, len2, shift + dy, 0.0);
                    let dd = abs(shift + dy);
                    if (length(pos) > abs(shift + dy) * 1.5) {
                        if (vertexNum < 6.5) {
                            pos = vec2f((shift + dy) * norm.x - dd * norm.y, (shift + dy) * norm.y + dd * norm.x);
                        } else {
                            pos = vec2f((shift + dy) * norm2.x + dd * norm2.y, (shift + dy) * norm2.y - dd * norm2.x);
                        }
                    }
                } else if (jointType >= MITER && jointType < MITER + 3.5) {
                    pos = doBisect(norm, segLen, norm2, len2, shift + dy, 0.0);
                } else if (jointType >= BEVEL && jointType < BEVEL + 1.5) {
                    let dd = side / resolution;
                    if (vertexNum < 6.5) {
                        pos = (shift + dy) * norm + dd * norm3;
                    } else {
                        pos = (shift + dy) * norm2 + dd * norm3;
                    }
                }
            }

            if (jointType >= ROUND && jointType < ROUND + 1.5) {
                output.vArc = vec4f(side * dot(pos, norm3), pos.x * norm3.y - pos.y * norm3.x, dot(norm, norm3) * (lineWidth + side * shift), lineWidth + side * shift);
                output.vType = 3.0;
            } else if (jointType >= MITER && jointType < MITER + 3.5) {
                output.vType = 1.0;
            } else if (jointType >= BEVEL && jointType < BEVEL + 1.5) {
                output.vType = 4.0;
                output.vArc = vec4f(output.vArc.x, output.vArc.y, dot(norm, norm3) * (lineWidth + side * shift) - side * dot(pos, norm3), output.vArc.w);
            }

            dy = side * (dot(pos, norm) - shift);
            dy2 = side * (dot(pos, norm2) - shift);
        }

        pos += base;
        output.vLine1 = vec4f(dy * resolution, output.vLine1.y * resolution, output.vLine1.z, output.vLine1.w);
        output.vLine2 = vec4f(dy2 * resolution, output.vLine2.y * resolution, output.vLine2.z, output.vLine2.w);
        output.vArc = output.vArc * resolution;
        output.vTravel = vec2f(input.aTravel * avgScale + dot(pos - pointA, vec2f(-norm.y, norm.x)), avgScale);
    }

    /* TEXTURE COORDINATES */
    output.position = vec4f((globalUniforms.uProjectionMatrix * vec3f(pos, 1.0)).xy, 0.0, 1.0);
    // The uniform is multiplied by alpha already.
    output.vColor = vec4f(input.aColor.rgb * input.aColor.a, input.aColor.a) * globalUniforms.uWorldColorAlpha;

    return output;
}

fn pixelLine(x: f32) -> f32 {
    return clamp(x + 0.5, 0.0, 1.0);
}

@fragment
fn fs_main(input: Varying) -> @location(0) vec4f {
    var alpha: f32 = 1.0;
    let vLine1 = input.vLine1;
    let vLine2 = input.vLine2;
    let vArc = input.vArc;
    if (input.vType < 0.5) {
        let left = pixelLine(-vLine1.y - vLine1.x);
        let right = pixelLine(vLine1.y - vLine1.x);
        let near = vLine2.x - 0.5;
        let far = min(vLine2.x + 0.5, 0.0);
        let top = vLine2.y - 0.5;
        let bottom = min(vLine2.y + 0.5, 0.0);
        alpha = (right - left) * max(bottom - top, 0.0) * max(far - near, 0.0);
    } else if (input.vType < 1.5) {
        let a1 = pixelLine(-vLine1.y - vLine1.x);
        let a2 = pixelLine(vLine1.y - vLine1.x);
        let b1 = pixelLine(-vLine2.y - vLine2.x);
        let b2 = pixelLine(vLine2.y - vLine2.x);
        alpha = a2 * b2 - a1 * b1;
    } else if (input.vType < 2.5) {
        alpha *= max(min(vLine1.x + 0.5, 1.0), 0.0);
        alpha *= max(min(vLine1.y + 0.5, 1.0), 0.0);
        alpha *= max(min(vLine1.z + 0.5, 1.0), 0.0);
    } else if (input.vType < 3.5) {
        let a1 = pixelLine(-vLine1.y - vLine1.x);
        let a2 = pixelLine(vLine1.y - vLine1.x);
        let b1 = pixelLine(-vLine2.y - vLine2.x);
        let b2 = pixelLine(vLine2.y - vLine2.x);
        let alpha_miter = a2 * b2 - a1 * b1;
        let alpha_plane = clamp(vArc.z - vArc.x + 0.5, 0.0, 1.0);
        let d = length(vArc.xy);
        let circle_hor = max(min(vArc.w, d + 0.5) - max(-vArc.w, d - 0.5), 0.0);
        let circle_vert = min(vArc.w * 2.0, 1.0);
        let alpha_circle = circle_hor * circle_vert;
        alpha = min(alpha_miter, max(alpha_circle, alpha_plane));
    } else {
        let a1 = pixelLine(-vLine1.y - vLine1.x);
        let a2 = pixelLine(vLine1.y - vLine1.x);
        let b1 = pixelLine(-vLine2.y - vLine2.x);
        let b2 = pixelLine(vLine2.y - vLine2.x);
        alpha = a2 * b2 - a1 * b1;
        alpha *= clamp(vArc.z + 0.5, 0.0, 1.0);
    }
    /* DASHES */
    let uvDx = dpdx(input.vTextureCoord);
    let uvDy = dpdy(input.vTextureCoord);
    return input.vColor * sampleTexture(input.vTextureId, input.vTextureCoord, uvDx, uvDy) * alpha;
}
