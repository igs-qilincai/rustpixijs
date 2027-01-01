//! Recomputes every color from its channels.
//!
//! Ported from PixiJS v8.24.0 src/filters/defaults/color-matrix/ColorMatrixFilter.ts and colorMatrixFilter.wgsl (MIT, see
//! THIRD_PARTY_NOTICES.md), which are partly based on glfx.js. The rotation of hues is written from its definition.

use rpixi_core::interface::{
    Filter, FilterProgram, Shader, ShaderResource, UniformGroup, UniformValue,
};

use super::shared_source;

/// Four rows for red, green, blue and alpha of the result. Each has the factors for red, green, blue and alpha of the
/// original color, and something that is added to it. Colors go from 0 to 1 and are not multiplied by alpha.
pub type ColorMatrix = [f32; 20];

const IDENTITY: ColorMatrix = [
    1.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 0.0,
];

const BLACK_AND_WHITE: ColorMatrix = [
    0.3, 0.6, 0.1, 0.0, 0.0, 0.3, 0.6, 0.1, 0.0, 0.0, 0.3, 0.6, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    0.0,
];

const SEPIA: ColorMatrix = [
    0.393, 0.7689999, 0.189, 0.0, 0.0, 0.349, 0.6859999, 0.16799998, 0.0, 0.0, 0.272, 0.5339999,
    0.131, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
];

const TECHNICOLOR: ColorMatrix = [
    1.9125278,
    -0.8545345,
    -0.09155508,
    0.0,
    0.046249427,
    -0.30878335,
    1.7658908,
    -0.10601743,
    0.0,
    -0.2758904,
    -0.23110338,
    -0.7501899,
    1.8475978,
    0.0,
    0.12137624,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
];

const POLAROID: ColorMatrix = [
    1.438, -0.062, -0.062, 0.0, 0.0, -0.122, 1.378, -0.122, 0.0, 0.0, -0.016, -0.016, 1.483, 0.0,
    0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
];

const KODACHROME: ColorMatrix = [
    1.1285583,
    -0.39673823,
    -0.03992559,
    0.0,
    0.24991995,
    -0.1640434,
    1.0835252,
    -0.054988053,
    0.0,
    0.09698983,
    -0.1678601,
    -0.56034166,
    1.6014851,
    0.0,
    0.13972482,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
];

const BROWNI: ColorMatrix = [
    0.59970236,
    0.34553242,
    -0.27082986,
    0.0,
    0.18600756,
    -0.03770325,
    0.86095774,
    0.15059553,
    0.0,
    -0.14497417,
    0.24113636,
    -0.07441038,
    0.4497218,
    0.0,
    -0.029655198,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
];

const VINTAGE: ColorMatrix = [
    0.6279346,
    0.32021835,
    -0.039654084,
    0.0,
    0.03784818,
    0.025783977,
    0.64411885,
    0.032591276,
    0.0,
    0.029265996,
    0.046605557,
    -0.0851233,
    0.5241648,
    0.0,
    0.02023212,
    0.0,
    0.0,
    0.0,
    1.0,
    0.0,
];

const LSD: ColorMatrix = [
    2.0, -0.4, 0.5, 0.0, 0.0, -0.5, 2.0, -0.4, 0.0, 0.0, -0.4, -0.5, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    1.0, 0.0,
];

/// Without the row for alpha.
const PREDATOR: [f32; 15] = [
    11.224131, -4.794487, -2.8746119, 0.0, 0.40342438, -3.6330698, 9.193157, -2.9518108, 0.0,
    -1.316135, -3.2184198, -4.237503, 7.476448, 0.0, 0.8044459,
];

const WGSL: &str = "\
struct ColorMatrixUniforms {
    uColorMatrix: array<vec4f, 5>,
    uAlpha: f32,
}
@group(1) @binding(0) var<uniform> colorMatrixUniforms: ColorMatrixUniforms;

@fragment
fn mainFragment(@location(0) uv: vec2f) -> @location(0) vec4f {
    var c = textureSample(uTexture, uSampler, uv);
    if (colorMatrixUniforms.uAlpha == 0.0) {
        return c;
    }
    if (c.a > 0.0) {
        c = vec4f(c.rgb / c.a, c.a);
    }
    let cm = colorMatrixUniforms.uColorMatrix;
    let result = vec4f(
        dot(cm[0], c) + cm[1].x,
        dot(vec4f(cm[1].yzw, cm[2].x), c) + cm[2].y,
        dot(vec4f(cm[2].zw, cm[3].xy), c) + cm[3].z,
        dot(vec4f(cm[3].w, cm[4].xyz), c) + cm[4].w,
    );
    let rgb = mix(c.rgb, result.rgb, colorMatrixUniforms.uAlpha);
    return vec4f(rgb * result.a, result.a);
}
";

/// Applies a [`ColorMatrix`] to every pixel. Clones are the same filter.
///
/// The methods that set a common matrix replace the current one, or are added to it if `multiply` is set. Then the
/// present matrix applies to the result of the new one.
#[derive(Clone, Debug)]
pub struct ColorMatrixFilter(UniformGroup);

impl Default for ColorMatrixFilter {
    fn default() -> Self {
        Self::new()
    }
}

/// The third filter that has the effect of `b` and then that of `a`.
fn product(a: &ColorMatrix, b: &ColorMatrix) -> ColorMatrix {
    std::array::from_fn(|index| {
        let (row, column) = (index / 5 * 5, index % 5);
        let sum: f32 = (0..4).map(|k| a[row + k] * b[k * 5 + column]).sum();
        if column == 4 { sum + a[row + 4] } else { sum }
    })
}

/// With the last row of the identity.
const fn with_colors(rows: [[f32; 5]; 3]) -> ColorMatrix {
    let [[a, b, c, d, e], [f, g, h, i, j], [k, l, m, n, o]] = rows;
    [
        a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, 0.0, 0.0, 0.0, 1.0, 0.0,
    ]
}

/// The same for all three colors: `own` is the factor of the color itself, `other` that of the others.
const fn symmetric(own: f32, other: f32, offset: f32) -> ColorMatrix {
    with_colors([
        [own, other, other, 0.0, offset],
        [other, own, other, 0.0, offset],
        [other, other, own, 0.0, offset],
    ])
}

fn channels(color: [u8; 3]) -> [f32; 3] {
    color.map(|channel| f32::from(channel) / 255.0)
}

impl ColorMatrixFilter {
    /// Does not change anything yet.
    pub fn new() -> Self {
        Self(UniformGroup::new([
            ("uColorMatrix", packed(&IDENTITY)),
            ("uAlpha", UniformValue::F32(1.0)),
        ]))
    }

    /// For [`Effects::filters`](rpixi_core::interface::Effects::filters). Changes of this filter apply to all that it
    /// returned.
    pub fn filter(&self) -> Filter {
        let source = shared_source!("color matrix", WGSL);
        let uniforms = ShaderResource::Uniforms(self.0.clone());
        let shader = Shader::new(source).with("colorMatrixUniforms", uniforms);
        Filter::new(FilterProgram::Shader(shader))
    }

    pub fn matrix(&self) -> ColorMatrix {
        match self.0.get("uColorMatrix") {
            Some(UniformValue::Vec4Array(rows)) => {
                let mut values = rows.as_flattened().iter().copied();
                std::array::from_fn(|_| values.next().unwrap_or_default())
            }
            _ => IDENTITY,
        }
    }

    pub fn set_matrix(&self, matrix: &ColorMatrix) {
        super::set(&self.0, "uColorMatrix", packed(matrix));
    }

    /// How much of the effect is there: 0 for none, 1 for all of it.
    pub fn alpha(&self) -> f32 {
        super::get(&self.0, "uAlpha")
    }

    pub fn set_alpha(&self, alpha: f32) {
        super::set(&self.0, "uAlpha", alpha);
    }

    fn load(&self, matrix: &ColorMatrix, multiply: bool) {
        if multiply {
            self.set_matrix(&product(&self.matrix(), matrix));
        } else {
            self.set_matrix(matrix);
        }
    }

    /// Multiplies all colors with `factor`. 0 is black.
    pub fn brightness(&self, factor: f32, multiply: bool) {
        self.load(&symmetric(factor, 0.0, 0.0), multiply);
    }

    /// Multiplies with a color.
    pub fn tint(&self, color: [u8; 3], multiply: bool) {
        let [r, g, b] = channels(color);
        let matrix = with_colors([
            [r, 0.0, 0.0, 0.0, 0.0],
            [0.0, g, 0.0, 0.0, 0.0],
            [0.0, 0.0, b, 0.0, 0.0],
        ]);
        self.load(&matrix, multiply);
    }

    /// Shades of grey. `scale` is the weight of each color, 0 is black.
    #[doc(alias = "grayscale")]
    pub fn greyscale(&self, scale: f32, multiply: bool) {
        self.load(&symmetric(scale, scale, 0.0), multiply);
    }

    /// Shades of grey that are as bright as the color looks.
    pub fn black_and_white(&self, multiply: bool) {
        self.load(&BLACK_AND_WHITE, multiply);
    }

    /// Turns all hues by an angle in degrees.
    pub fn hue(&self, degrees: f32, multiply: bool) {
        // A rotation around the axis of the greys. They stay, and the sum of the channels does, too.
        let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
        let along = (1.0 - cos) / 3.0;
        let across = sin / 3.0_f64.sqrt();
        let (own, next, previous) = (cos + along, along - across, along + across);
        let [own, next, previous] = [own, next, previous].map(|value| value as f32);
        let matrix = with_colors([
            [own, next, previous, 0.0, 0.0],
            [previous, own, next, 0.0, 0.0],
            [next, previous, own, 0.0, 0.0],
        ]);
        self.load(&matrix, multiply);
    }

    /// 0 changes nothing. Less than that brings all colors closer to a medium grey, more brings them away from it.
    pub fn contrast(&self, amount: f32, multiply: bool) {
        self.load(&symmetric(amount + 1.0, 0.0, -0.5 * amount), multiply);
    }

    /// 0 changes nothing, -1 leads to shades of grey, and more than 0 to stronger colors.
    pub fn saturate(&self, amount: f32, multiply: bool) {
        let own = amount * 2.0 / 3.0 + 1.0;
        self.load(&symmetric(own, (own - 1.0) * -0.5, 0.0), multiply);
    }

    /// Replaces the matrix by one for shades of grey.
    pub fn desaturate(&self) {
        self.saturate(-1.0, false);
    }

    /// The opposite colors.
    pub fn negative(&self, multiply: bool) {
        let matrix = with_colors([
            [-1.0, 0.0, 0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0, 1.0, 0.0],
        ]);
        self.load(&matrix, multiply);
    }

    pub fn sepia(&self, multiply: bool) {
        self.load(&SEPIA, multiply);
    }

    pub fn technicolor(&self, multiply: bool) {
        self.load(&TECHNICOLOR, multiply);
    }

    pub fn polaroid(&self, multiply: bool) {
        self.load(&POLAROID, multiply);
    }

    /// Exchanges red and blue.
    pub fn to_bgr(&self, multiply: bool) {
        let matrix = with_colors([
            [0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0, 0.0],
        ]);
        self.load(&matrix, multiply);
    }

    pub fn kodachrome(&self, multiply: bool) {
        self.load(&KODACHROME, multiply);
    }

    pub fn browni(&self, multiply: bool) {
        self.load(&BROWNI, multiply);
    }

    pub fn vintage(&self, multiply: bool) {
        self.load(&VINTAGE, multiply);
    }

    /// PixiJS has 0.2, 0.15, `[0xff, 0xe5, 0x80]` and `[0x33, 0x80, 0x00]` unless it gets something else.
    pub fn color_tone(
        &self,
        desaturation: f32,
        toned: f32,
        light: [u8; 3],
        dark: [u8; 3],
        multiply: bool,
    ) {
        let [light_r, light_g, light_b] = channels(light);
        let [dark_r, dark_g, dark_b] = channels(dark);
        let (r, g, b) = (light_r - dark_r, light_g - dark_g, light_b - dark_b);
        let matrix = [
            0.3,
            0.59,
            0.11,
            0.0,
            0.0, //
            light_r,
            light_g,
            light_b,
            desaturation,
            0.0, //
            dark_r,
            dark_g,
            dark_b,
            toned,
            0.0, //
            r,
            g,
            b,
            0.0,
            0.0,
        ];
        self.load(&matrix, multiply);
    }

    /// PixiJS has an intensity of 0.1 unless it gets something else.
    pub fn night(&self, intensity: f32, multiply: bool) {
        let matrix = with_colors([
            [intensity * -2.0, -intensity, 0.0, 0.0, 0.0],
            [-intensity, 0.0, intensity, 0.0, 0.0],
            [0.0, intensity, intensity * 2.0, 0.0, 0.0],
        ]);
        self.load(&matrix, multiply);
    }

    /// Like a picture of temperatures.
    pub fn predator(&self, amount: f32, multiply: bool) {
        let mut matrix = IDENTITY;
        for (value, factor) in matrix.iter_mut().zip(PREDATOR) {
            *value = factor * amount;
        }
        self.load(&matrix, multiply);
    }

    pub fn lsd(&self, multiply: bool) {
        self.load(&LSD, multiply);
    }

    /// Goes back to a matrix that does not change anything.
    pub fn reset(&self) {
        self.set_matrix(&IDENTITY);
    }
}

fn packed(matrix: &ColorMatrix) -> UniformValue {
    UniformValue::Vec4Array(matrix.as_chunks().0.to_vec())
}

/// Ported from PixiJS v8.24.0 src/filters/defaults/color-matrix/__tests__/ColorMatrixFilter.test.ts.
#[cfg(test)]
mod tests {
    use super::*;

    type Operation = fn(&ColorMatrixFilter, bool);

    const OPERATIONS: [Operation; 19] = [
        |filter, multiply| filter.brightness(0.5, multiply),
        |filter, multiply| filter.tint([255, 0, 0], multiply),
        |filter, multiply| filter.greyscale(0.5, multiply),
        |filter, multiply| filter.black_and_white(multiply),
        |filter, multiply| filter.hue(120.0, multiply),
        |filter, multiply| filter.contrast(0.5, multiply),
        |filter, multiply| filter.saturate(1.0, multiply),
        |filter, multiply| filter.negative(multiply),
        |filter, multiply| filter.sepia(multiply),
        |filter, multiply| filter.technicolor(multiply),
        |filter, multiply| filter.polaroid(multiply),
        |filter, multiply| filter.to_bgr(multiply),
        |filter, multiply| filter.kodachrome(multiply),
        |filter, multiply| filter.browni(multiply),
        |filter, multiply| filter.vintage(multiply),
        |filter, multiply| filter.color_tone(0.2, 0.14, [255; 3], [0; 3], multiply),
        |filter, multiply| filter.night(1.0, multiply),
        |filter, multiply| filter.predator(1.0, multiply),
        |filter, multiply| filter.lsd(multiply),
    ];

    #[test]
    fn a_new_filter_changes_nothing() {
        let filter = ColorMatrixFilter::new();
        assert_eq!(filter.alpha(), 1.0);
        filter.set_alpha(0.5);
        assert_eq!(filter.alpha(), 0.5);
        assert_eq!(filter.matrix(), IDENTITY);
    }

    fn applied(matrix: &ColorMatrix, [r, g, b, a]: [f32; 4]) -> [f32; 4] {
        std::array::from_fn(|row| {
            let row = &matrix[row * 5..][..5];
            row[0] * r + row[1] * g + row[2] * b + row[3] * a + row[4]
        })
    }

    /// Upstream only counts the calls of `_multiply`.
    #[test]
    fn all_operations_can_be_combined() {
        // No operation leaves it as it is.
        let mut before = IDENTITY;
        before[0] = 0.25;
        before[9] = 0.5;
        let color = [0.1, 0.4, 0.7, 0.9];
        for (index, operation) in OPERATIONS.iter().enumerate() {
            let results = [
                (IDENTITY, false),
                (IDENTITY, true),
                (before, false),
                (before, true),
            ];
            let [alone, first, replaced, combined] = results.map(|(matrix, multiply)| {
                let filter = ColorMatrixFilter::new();
                filter.set_matrix(&matrix);
                operation(&filter, multiply);
                filter.matrix()
            });
            assert_eq!(alone, first, "{index}");
            assert_eq!(alone, replaced, "{index}");
            assert_ne!(alone, IDENTITY, "{index}");
            let expected = applied(&before, applied(&alone, color));
            for (a, b) in applied(&combined, color).iter().zip(expected) {
                assert!((a - b).abs() < 1e-4, "{index}: {a} and {b}");
            }
        }
        let filter = ColorMatrixFilter::new();
        filter.set_matrix(&before);
        filter.desaturate();
        assert_ne!(filter.matrix(), before);
        filter.reset();
        assert_eq!(filter.matrix(), IDENTITY);
    }

    /// What the operations of PixiJS v8.24.0 make out of one color. `color_tone` is not among them, because 0 is a
    /// missing color there.
    #[test]
    fn operations_give_the_same_colors_as_upstream() {
        const COLORS: [[f32; 3]; 18] = [
            [0.05, 0.2, 0.35],
            [0.1, 0.0, 0.0],
            [0.6, 0.6, 0.6],
            [0.34, 0.34, 0.34],
            [0.7, 0.1, 0.4],
            [-0.1, 0.35, 0.8],
            [-0.2, 0.4, 1.0],
            [0.8, 0.5, 0.2],
            [0.4792, 0.4269, 0.3325],
            [-0.1684, 0.3254, 1.0915],
            [0.0756, 0.4536, 1.0301],
            [0.7, 0.4, 0.1],
            [0.1761, 0.4755, 1.0198],
            [0.1946, 0.3011, 0.2795],
            [0.201, 0.3123, 0.3578],
            [-0.6, 0.6, 1.8],
            [-2.4042, -0.0684, 4.0211],
            [0.39, 0.47, 1.86],
        ];
        const COLOR_TONE: usize = 15;
        let operations = OPERATIONS.iter().enumerate();
        let operations = operations.filter(|(index, _)| *index != COLOR_TONE);
        for ((index, operation), [r, g, b]) in operations.zip(COLORS) {
            let filter = ColorMatrixFilter::new();
            operation(&filter, false);
            let shown = applied(&filter.matrix(), [0.1, 0.4, 0.7, 0.9]);
            for (shown, expected) in shown.into_iter().zip([r, g, b, 0.9]) {
                let difference = (shown - expected).abs();
                assert!(difference < 2e-4, "{index}: {shown} and {expected}");
            }
        }
    }
}
