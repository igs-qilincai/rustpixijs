//! Finds the declarations in WGSL that resources and vertices are matched with by name.
//!
//! naga could do it, but builds for WebGPU only do not contain it otherwise, and it would triple their size.

/// A resource variable such as `@group(1) @binding(0) var<uniform> light: Light;`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub group: u32,
    pub binding: u32,
    pub name: String,
    /// `uniform` and `storage` for example, empty for textures and samplers.
    pub address_space: String,
    /// Without spaces, like `texture_2d<f32>`.
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Struct {
    pub name: String,
    pub members: Vec<Member>,
    /// Whether attributes change where the members are.
    has_own_layout: bool,
}

/// A member of a struct, or a parameter of a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub ty: String,
    pub location: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Function {
    name: String,
    parameters: Vec<Member>,
}

/// What a WGSL source declares. Mistakes in the source are left to the compiler; here they only lead to something missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declarations {
    pub variables: Vec<Variable>,
    pub structs: Vec<Struct>,
    functions: Vec<Function>,
}

/// Words, and all other characters one by one. Comments and white space are left out.
fn tokens(source: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let is_word = |character: char| character.is_alphanumeric() || character == '_';
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            comment_length(rest)
        } else if is_word(first) {
            let end = rest.find(|character| !is_word(character));
            let end = end.unwrap_or(rest.len());
            tokens.push(&rest[..end]);
            end
        } else {
            let end = first.len_utf8();
            if !first.is_whitespace() {
                tokens.push(&rest[..end]);
            }
            end
        };
        rest = &rest[length..];
    }
    tokens
}

/// Block comments can contain others.
fn comment_length(source: &str) -> usize {
    let mut depth = 0;
    let mut position = 0;
    while position < source.len() {
        let rest = &source.as_bytes()[position..];
        if rest.starts_with(b"/*") {
            depth += 1;
            position += 2;
        } else if rest.starts_with(b"*/") {
            depth -= 1;
            position += 2;
            if depth == 0 {
                return position;
            }
        } else {
            position += 1;
        }
    }
    source.len()
}

struct Parser<'a> {
    tokens: Vec<&'a str>,
    position: usize,
}

/// The attributes before a declaration.
#[derive(Default)]
struct Attributes {
    group: Option<u32>,
    binding: Option<u32>,
    location: Option<u32>,
    has_own_layout: bool,
}

fn number(token: &str) -> Option<u32> {
    let digits = token.trim_end_matches(['u', 'i']);
    match digits.strip_prefix("0x") {
        Some(digits) => u32::from_str_radix(digits, 16).ok(),
        None => digits.parse().ok(),
    }
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.tokens.get(self.position).copied()
    }

    fn next(&mut self) -> Option<&'a str> {
        let token = self.peek()?;
        self.position += 1;
        Some(token)
    }

    fn accept(&mut self, token: &str) -> bool {
        let is_next = self.peek() == Some(token);
        self.position += usize::from(is_next);
        is_next
    }

    /// Takes everything up to one of the `ends` that is not inside of brackets, without the end.
    fn until(&mut self, ends: &[&str]) -> String {
        let mut text = String::new();
        let mut depth = 0_u32;
        while let Some(token) = self.peek() {
            if depth == 0 && ends.contains(&token) {
                break;
            }
            match token {
                "<" | "(" | "[" | "{" => depth += 1,
                ">" | ")" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            text.push_str(token);
            self.position += 1;
        }
        text
    }

    /// Skips the body of a function, in which `<` can be an operator.
    fn skip_block(&mut self) {
        let mut depth = 0_u32;
        while let Some(token) = self.next() {
            match token {
                "{" => depth += 1,
                "}" if depth <= 1 => break,
                "}" => depth -= 1,
                _ => {}
            }
        }
    }

    fn attributes(&mut self) -> Attributes {
        let mut attributes = Attributes::default();
        while self.accept("@") {
            let name = self.next().unwrap_or_default();
            if self.accept("(") {
                let argument = self.until(&[")"]);
                self.accept(")");
                match name {
                    "group" => attributes.group = number(&argument),
                    "binding" => attributes.binding = number(&argument),
                    "location" => attributes.location = number(&argument),
                    "align" | "size" => attributes.has_own_layout = true,
                    _ => {}
                }
            }
        }
        attributes
    }

    /// The members of a struct or the parameters of a function, up to and including `end`.
    fn members(&mut self, end: &str) -> (Vec<Member>, bool) {
        let mut members = Vec::new();
        let mut has_own_layout = false;
        while self.peek().is_some() && !self.accept(end) {
            let before = self.position;
            let attributes = self.attributes();
            has_own_layout |= attributes.has_own_layout;
            let name = self.next().unwrap_or_default();
            if name != end && self.accept(":") {
                members.push(Member {
                    name: name.to_owned(),
                    ty: self.until(&[",", end]),
                    location: attributes.location,
                });
                self.accept(",");
            } else {
                // Nothing that this understands. It must go on in any case.
                self.position = before + 1;
            }
        }
        (members, has_own_layout)
    }
}

/// Alignment and size in bytes of a scalar, vector or matrix with 32-bit components.
fn basic_layout(ty: &str) -> Option<(u32, u32)> {
    let ty = match ty.strip_suffix('>') {
        Some(ty) => {
            let (ty, component) = ty.split_once('<')?;
            matches!(component, "f32" | "i32" | "u32").then_some(ty)?
        }
        None if matches!(ty, "f32" | "i32" | "u32") => return Some((4, 4)),
        None => ty.strip_suffix(['f', 'i', 'u'])?,
    };
    let vector = |rows: &str| match rows {
        "2" => Some((8, 8)),
        "3" => Some((16, 12)),
        "4" => Some((16, 16)),
        _ => None,
    };
    if let Some(rows) = ty.strip_prefix("vec") {
        return vector(rows);
    }
    let (columns, rows) = ty.strip_prefix("mat")?.split_once('x')?;
    let (align, _) = vector(rows)?;
    let columns: u32 = columns.parse().ok()?;
    Some((align, columns.min(4) * align))
}

/// Structs cannot contain themselves, but a broken source could say so.
const MAX_DEPTH: u32 = 16;

impl Declarations {
    /// Bytes that a uniform of a type takes. `None` if this cannot tell.
    pub fn size_of(&self, ty: &str) -> Option<u32> {
        self.layout_of(ty, MAX_DEPTH).map(|(_, size)| size)
    }

    fn layout_of(&self, ty: &str, depth: u32) -> Option<(u32, u32)> {
        if let Some(basic) = basic_layout(ty) {
            return Some(basic);
        }
        let depth = depth.checked_sub(1)?;
        if let Some(array) = ty.strip_prefix("array<") {
            let (element, count) = array.strip_suffix('>')?.rsplit_once(',')?;
            let (align, size) = self.layout_of(element, depth)?;
            let stride = size.checked_next_multiple_of(align)?;
            return Some((align, stride.checked_mul(number(count)?)?));
        }
        let mut structs = self.structs.iter();
        let found = structs.find(|other| other.name == ty && !other.has_own_layout)?;
        let (mut align, mut end) = (1, 0_u32);
        for member in &found.members {
            let (member_align, size) = self.layout_of(&member.ty, depth)?;
            align = align.max(member_align);
            end = end
                .checked_next_multiple_of(member_align)?
                .checked_add(size)?;
        }
        Some((align, end.checked_next_multiple_of(align)?))
    }

    pub fn parse(source: &str) -> Self {
        let mut declarations = Self::default();
        let mut parser = Parser {
            tokens: tokens(source),
            position: 0,
        };
        while parser.peek().is_some() {
            let attributes = parser.attributes();
            match parser.next() {
                Some("struct") => {
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept("{") {
                        let (members, has_own_layout) = parser.members("}");
                        declarations.structs.push(Struct {
                            name,
                            members,
                            has_own_layout,
                        });
                    }
                }
                Some("fn") => {
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept("(") {
                        let (parameters, _) = parser.members(")");
                        declarations.functions.push(Function { name, parameters });
                    }
                    parser.skip_block();
                }
                Some("var") => {
                    let mut address_space = String::new();
                    if parser.accept("<") {
                        address_space = parser.until(&[",", ">"]);
                        parser.until(&[">"]);
                        parser.accept(">");
                    }
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept(":") {
                        let ty = parser.until(&["=", ";"]);
                        if let (Some(group), Some(binding)) = (attributes.group, attributes.binding)
                        {
                            declarations.variables.push(Variable {
                                group,
                                binding,
                                name,
                                address_space,
                                ty,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        declarations
    }

    /// The vertex attributes that an entry point reads, whether they are parameters or in a struct.
    pub fn inputs(&self, entry_point: &str) -> Vec<&Member> {
        let mut functions = self.functions.iter();
        let Some(function) = functions.find(|function| function.name == entry_point) else {
            return Vec::new();
        };
        let mut inputs = Vec::new();
        for parameter in &function.parameters {
            if parameter.location.is_some() {
                inputs.push(parameter);
            }
            let mut structs = self.structs.iter();
            if let Some(found) = structs.find(|other| other.name == parameter.ty) {
                let members = found.members.iter();
                inputs.extend(members.filter(|member| member.location.is_some()));
            }
        }
        inputs
    }
}

/// Ported from PixiJS v8.24.0
/// src/rendering/renderers/gpu/shader/utils/__tests__/extractStructAndGroups.test.ts (MIT, see THIRD_PARTY_NOTICES.md),
/// with a texture instead of the storage buffer. The others are new.
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn variable(group: u32, binding: u32, name: &str, space: &str, ty: &str) -> Variable {
        Variable {
            group,
            binding,
            name: name.to_owned(),
            address_space: space.to_owned(),
            ty: ty.to_owned(),
        }
    }

    fn member(name: &str, ty: &str, location: Option<u32>) -> Member {
        Member {
            name: name.to_owned(),
            ty: ty.to_owned(),
            location,
        }
    }

    #[test]
    fn extracts_groups_and_structs() {
        let found = Declarations::parse(
            "
            struct Particle {
                position : vec2f,
                velocity : vec2f,
            }
            @group(0) @binding(0) var particles : texture_2d<f32>;
            @group(0) @binding(1) var<uniform> deltaTime : f32;
            ",
        );
        assert_eq!(
            found.variables,
            [
                variable(0, 0, "particles", "", "texture_2d<f32>"),
                variable(0, 1, "deltaTime", "uniform", "f32"),
            ]
        );
        let members = vec![
            member("position", "vec2f", None),
            member("velocity", "vec2f", None),
        ];
        let name = "Particle".to_owned();
        assert_eq!(
            found.structs,
            [Struct {
                name,
                members,
                has_own_layout: false,
            }]
        );
    }

    #[test]
    fn finds_nothing_without_groups_and_structs() {
        let found = Declarations::parse(
            "
            @vertex fn main() -> @builtin(position) vec4f {
                return vec4f(0.0);
            }
            ",
        );
        assert_eq!((found.variables.len(), found.structs.len()), (0, 0));
        assert!(found.inputs("main").is_empty());
    }

    #[test]
    fn finds_what_a_vertex_shader_reads() {
        let source = "
            // @group(9) @binding(9) var<uniform> commented: f32;
            /* /* nested */ struct Hidden { a: f32 } */
            alias Color = vec4<f32>;
            const count = array<vec2<f32>, 2>(vec2f(0), vec2f(1));
            override scale: f32 = 1.0;
            struct Input {
                @location(2) @interpolate(flat) aIndex: vec2<u32>,
                @builtin(instance_index) instance: u32
            };
            @binding(1) @group(0x1) var<storage, read> list: array<vec4<f32>, 3>;
            var<private> hidden: f32 = 1.0;
            fn helper(a: f32) -> f32 { if a < 1.0 { return a; } return -a; }
            @vertex
            fn vs_main(@location(0) aPosition: vec2f, input: Input, @location(1u) aUV: vec2f,)
                -> @builtin(position) vec4f { var x: f32 = 1.0; return vec4f(aPosition, x, 1.0); }
            @fragment fn fs_main(@location(0) color: vec4f) -> @location(0) vec4f { return color; }
        ";
        let found = Declarations::parse(source);
        assert_eq!(
            found.variables,
            [variable(1, 1, "list", "storage", "array<vec4<f32>,3>")]
        );
        let input = member("aIndex", "vec2<u32>", Some(2));
        assert_eq!(
            found.inputs("vs_main"),
            [
                &member("aPosition", "vec2f", Some(0)),
                &input,
                &member("aUV", "vec2f", Some(1)),
            ]
        );
        assert_eq!(found.structs.len(), 1);
        assert_eq!(found.inputs("other"), [&input; 0]);
    }

    #[test]
    fn sizes_follow_the_rules_of_wgsl() {
        let found = Declarations::parse(
            "
            struct Inner { a: vec3f, b: f32, c: vec2<u32> }
            struct Outer { x: f32, inner: Inner, list: array<Inner, 3>, m: mat3x2<f32> }
            struct Moved { @size(32) a: f32 }
            struct Endless { a: Endless }
            ",
        );
        for (ty, size) in [
            ("f32", Some(4)),
            ("vec3f", Some(12)),
            ("vec4<i32>", Some(16)),
            ("mat3x3f", Some(48)),
            ("mat4x2<f32>", Some(32)),
            ("array<vec3f,2>", Some(32)),
            ("array<f32,4u>", Some(16)),
            ("Inner", Some(32)),
            ("Outer", Some(176)),
            ("Moved", None),
            ("Endless", None),
            ("vec2<f16>", None),
            ("array<f32>", None),
            ("array<vec4f,4294967295>", None),
        ] {
            assert_eq!(found.size_of(ty), size, "{ty}");
        }
    }

    /// Sources come from applications, so they can contain anything.
    #[test]
    fn broken_sources_end() {
        let source = "struct A { @location(0) a: vec2<f32, @group(0) @binding(1) var<uniform> b: C; \
                      fn f(@location(1) x: f32 /* ä */ { } } ) var< fn struct @ @group( 1";
        for (start, _) in source.char_indices() {
            for (end, _) in source.char_indices().filter(|(end, _)| *end >= start) {
                Declarations::parse(&source[start..end]);
            }
        }
        Declarations::parse(&"(".repeat(100_000));
        Declarations::parse(&"/*".repeat(100_000));
    }

    /// naga, which compiles the sources, has to see the same.
    #[test]
    fn agrees_with_naga() {
        for source in [
            crate::shader::default_batch_shader(1),
            crate::shader::default_batch_shader(16),
        ] {
            let module = naga::front::wgsl::parse_str(&source).unwrap();
            let found = Declarations::parse(&source);
            let mut expected: Vec<_> = module
                .global_variables
                .iter()
                .filter_map(|(_, variable)| {
                    let binding = variable.binding.as_ref()?;
                    Some((binding.group, binding.binding, variable.name.clone()?))
                })
                .collect();
            let mut variables: Vec<_> = found
                .variables
                .iter()
                .map(|variable| (variable.group, variable.binding, variable.name.clone()))
                .collect();
            for (_, variable) in module.global_variables.iter() {
                let inner = &module.types[variable.ty].inner;
                if let naga::TypeInner::Struct { span, .. } = inner {
                    assert_eq!(found.size_of("GlobalUniforms"), Some(*span));
                }
            }
            expected.sort();
            variables.sort();
            assert_eq!(variables, expected);

            let entry = &module.entry_points[0];
            let inputs = entry.function.arguments.iter().filter_map(|argument| {
                let Some(naga::Binding::Location { location, .. }) = &argument.binding else {
                    return None;
                };
                Some((argument.name.clone()?, *location))
            });
            let found = found.inputs(&entry.name).into_iter();
            let found = found.filter_map(|input| Some((input.name.clone(), input.location?)));
            assert_eq!(found.collect::<Vec<_>>(), inputs.collect::<Vec<_>>());
        }
    }
}
