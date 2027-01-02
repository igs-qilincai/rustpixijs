//! Finds the declarations in WGSL that resources and vertices are matched with by name.
//!
//! naga could do it, but builds for WebGPU only do not contain it otherwise, and it would triple their size.

use std::borrow::Cow;
use std::ops::Range;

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
    /// For each member.
    attributes: Vec<MemberAttributes>,
}

/// What the source says about the place of a member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MemberAttributes {
    /// Where the member begins in the source, in bytes.
    start: usize,
    align: Option<Argument>,
    size: Option<Argument>,
}

/// A number in parentheses.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Argument {
    /// `None` if it is an expression.
    value: Option<u32>,
    /// Where it is in the source, in bytes.
    place: Range<usize>,
}

/// A member of a struct, or a parameter of a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub ty: String,
    pub location: Option<u32>,
    location_expression: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Function {
    name: String,
    parameters: Vec<Member>,
    result: Option<(Option<Argument>, String)>,
}

/// What a WGSL source declares. Mistakes in the source are left to the compiler; here they only lead to something missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declarations {
    pub variables: Vec<Variable>,
    pub structs: Vec<Struct>,
    functions: Vec<Function>,
    /// Names of types and what they stand for.
    aliases: Vec<(String, String)>,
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

/// WebGL2 needs a real nearest sampler even for a single depth texel. A
/// declaration alone is insufficient because the linker omits unused samplers.
/// Only rely on direct calls using the image's own sampler.
pub(super) fn samples_depth(source: &str, image: &str) -> bool {
    let tokens = tokens(source);
    let mut sampled = false;
    for (index, &token) in tokens.iter().enumerate() {
        if token != image {
            continue;
        }
        let left = &tokens[..index];
        let right = &tokens[index + 1..];
        match (left, right) {
            ([.., "var"], [":", ..]) | ([.., "."], _) => {}
            ([.., "textureDimensions" | "textureNumLevels", "("], _) => {}
            ([.., "textureSample" | "textureSampleLevel", "("], [",", sampler, ",", ..])
                if sampler.strip_suffix("Sampler") == Some(image) =>
            {
                sampled = true;
            }
            // Includes textureLoad and passing the texture to a helper that
            // could load it without ever using the sampler.
            _ => return false,
        }
    }
    sampled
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
    source: &'a str,
    /// Parts of the source.
    tokens: Vec<&'a str>,
    position: usize,
}

/// The attributes before a declaration.
#[derive(Default)]
struct Attributes {
    group: Option<u32>,
    binding: Option<u32>,
    location: Option<Argument>,
    align: Option<Argument>,
    size: Option<Argument>,
}

fn number(token: &str) -> Option<u32> {
    let digits = token.trim_end_matches(['u', 'i']);
    match digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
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

    /// Where the next token begins in the source, in bytes.
    fn place(&self) -> usize {
        let start = self.source.as_ptr() as usize;
        self.peek()
            .map_or(self.source.len(), |token| token.as_ptr() as usize - start)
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

    /// Attribute arguments can include shifts and comparisons. Their angle
    /// brackets do not delimit a type, and must not absorb following members.
    fn argument(&mut self) -> String {
        let mut text = String::new();
        let mut nested = 0_u32;
        while let Some(token) = self.peek() {
            match token {
                "(" => nested += 1,
                ")" if nested == 0 => break,
                ")" => nested -= 1,
                _ => {}
            }
            text.push_str(token);
            self.position += 1;
        }
        text
    }

    fn attributes(&mut self) -> Attributes {
        let mut attributes = Attributes::default();
        while self.accept("@") {
            let name = self.next().unwrap_or_default();
            if self.accept("(") {
                let start = self.place();
                let argument = self.argument();
                let place = start..self.place();
                self.accept(")");
                let layout = Argument {
                    value: number(argument.trim_end_matches(',')),
                    place,
                };
                match name {
                    "group" => attributes.group = layout.value,
                    "binding" => attributes.binding = layout.value,
                    "location" => attributes.location = Some(layout),
                    "align" => attributes.align = Some(layout),
                    "size" => attributes.size = Some(layout),
                    _ => {}
                }
            }
        }
        attributes
    }

    /// The members of a struct or the parameters of a function, up to and including `end`.
    fn members(&mut self, end: &str) -> (Vec<Member>, Vec<MemberAttributes>) {
        let mut members = Vec::new();
        let mut layouts = Vec::new();
        while self.peek().is_some() && !self.accept(end) {
            let (before, start) = (self.position, self.place());
            let attributes = self.attributes();
            let name = self.next().unwrap_or_default();
            if name != end && self.accept(":") {
                members.push(Member {
                    name: name.to_owned(),
                    ty: self.until(&[",", end]),
                    location_expression: attributes
                        .location
                        .as_ref()
                        .is_some_and(|a| a.value.is_none()),
                    location: attributes.location.and_then(|a| a.value),
                });
                layouts.push(MemberAttributes {
                    start,
                    align: attributes.align,
                    size: attributes.size,
                });
                self.accept(",");
            } else {
                // Nothing that this understands. It must go on in any case.
                self.position = before + 1;
            }
        }
        (members, layouts)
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

/// WebGL2 only takes uniforms whose size is a multiple of this.
pub const UNIFORM_UNIT: u32 = 16;

impl Declarations {
    /// Bytes that a uniform of a type takes. `None` if this cannot tell.
    pub fn size_of(&self, ty: &str) -> Option<u32> {
        self.layout_of(ty, MAX_DEPTH).map(|(_, size)| size)
    }

    /// What a name stands for.
    pub(super) fn resolve<'a>(&'a self, ty: &'a str) -> &'a str {
        let mut ty = ty;
        for _ in 0..MAX_DEPTH {
            match self.aliases.iter().find(|(name, _)| name == ty) {
                Some((_, other)) => ty = other,
                None => break,
            }
        }
        ty
    }

    fn find(&self, ty: &str) -> Option<&Struct> {
        self.structs.iter().find(|other| other.name == ty)
    }

    fn layout_of(&self, ty: &str, depth: u32) -> Option<(u32, u32)> {
        let ty = self.resolve(ty);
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
        let found = self.find(ty)?;
        let (align, _, end) = self.layout_of_members(found, depth)?;
        Some((align, end.checked_next_multiple_of(align)?))
    }

    /// The names of the structs in a type.
    fn contained<'a>(&'a self, ty: &'a str, depth: u32, names: &mut Vec<&'a str>) {
        let ty = self.resolve(ty);
        let Some(depth) = depth.checked_sub(1) else {
            return;
        };
        if let Some(array) = ty.strip_prefix("array<") {
            let element = array.strip_suffix('>').unwrap_or(array);
            let element = element
                .rsplit_once(',')
                .map_or(element, |(element, _)| element);
            self.contained(element, depth, names);
        } else if let Some(found) = self
            .find(ty)
            .filter(|found| !names.contains(&found.name.as_str()))
        {
            names.push(&found.name);
            for member in &found.members {
                self.contained(&member.ty, depth, names);
            }
        }
    }

    /// Whether [`fill_uniforms`] could do nothing about the size of a uniform, because only structs can be made larger.
    pub fn is_too_small(&self, ty: &str) -> bool {
        let size = self.size_of(ty);
        size.is_some_and(|size| !size.is_multiple_of(UNIFORM_UNIT))
            && self.find(self.resolve(ty)).is_none()
    }

    /// Whether a type has a matrix with columns of two numbers. WebGL2 expects more space between them.
    pub fn has_narrow_columns(&self, ty: &str) -> bool {
        let is_narrow = |ty: &str| {
            let ty = self.resolve(ty);
            let rows = ty.strip_prefix("mat").and_then(|ty| ty.split_once('x'));
            rows.is_some_and(|(_, rows)| rows.starts_with('2'))
        };
        let mut names = Vec::new();
        self.contained(ty, MAX_DEPTH, &mut names);
        let structs = names.iter().filter_map(|name| self.find(name));
        let mut members = structs.flat_map(|found| &found.members);
        is_narrow(ty) || members.any(|member| is_narrow(&member.ty))
    }

    /// The alignment of a struct, where its last member starts, and where that ends.
    fn layout_of_members(&self, found: &Struct, depth: u32) -> Option<(u32, u32, u32)> {
        let (mut align, mut start, mut end) = (1, 0_u32, 0_u32);
        let chosen = |own: &Option<Argument>, natural: u32| match own {
            Some(own) => own.value.filter(|value| *value > 0),
            None => Some(natural),
        };
        for (member, own) in found.members.iter().zip(&found.attributes) {
            let (natural_align, natural_size) = self.layout_of(&member.ty, depth)?;
            let member_align = chosen(&own.align, natural_align)?;
            let size = chosen(&own.size, natural_size)?;
            align = align.max(member_align);
            start = end.checked_next_multiple_of(member_align)?;
            end = start.checked_add(size)?;
        }
        Some((align, start, end))
    }

    pub fn parse(source: &str) -> Self {
        let mut declarations = Self::default();
        let mut parser = Parser {
            source,
            tokens: tokens(source),
            position: 0,
        };
        while parser.peek().is_some() {
            let attributes = parser.attributes();
            match parser.next() {
                Some("struct") => {
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept("{") {
                        let (members, attributes) = parser.members("}");
                        declarations.structs.push(Struct {
                            name,
                            members,
                            attributes,
                        });
                    }
                }
                Some("alias") => {
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept("=") {
                        let ty = parser.until(&[";"]);
                        declarations.aliases.push((name, ty));
                    }
                }
                Some("fn") => {
                    let name = parser.next().unwrap_or_default().to_owned();
                    if parser.accept("(") {
                        let (parameters, _) = parser.members(")");
                        let result = if parser.accept("-") && parser.accept(">") {
                            let attributes = parser.attributes();
                            Some((attributes.location, parser.until(&["{"])))
                        } else {
                            None
                        };
                        declarations.functions.push(Function {
                            name,
                            parameters,
                            result,
                        });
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

    /// Locations written by this entry point, excluding builtins such as fragment depth.
    /// Resolve aliases of both the result struct and its members.
    /// A location expressed as a constant requires WGSL evaluation. Report that
    /// separately so that a pipeline never disables writes to it by mistake.
    pub fn outputs(&self, entry_point: &str) -> Option<Vec<(u32, &str)>> {
        let function = self.functions.iter().find(|f| f.name == entry_point)?;
        let Some((location, ty)) = &function.result else {
            return Some(Vec::new());
        };
        let ty = self.resolve(ty);
        if let Some(location) = location {
            return Some(vec![(location.value?, ty)]);
        }
        if self.aliases.iter().any(|(name, _)| name == ty) {
            // The alias chain exceeded the traversal bound.
            return None;
        }
        let mut outputs = Vec::new();
        if let Some(result) = self.find(ty) {
            for member in &result.members {
                if member.location_expression {
                    return None;
                }
                if let Some(index) = member.location {
                    outputs.push((index, self.resolve(&member.ty)));
                }
            }
        }
        Some(outputs)
    }

    /// The vertex attributes that an entry point reads, whether they are parameters or in a struct.
    /// Include unresolved locations for a diagnostic when matching vertex slots.
    pub fn inputs(&self, entry_point: &str) -> Vec<&Member> {
        let mut functions = self.functions.iter();
        let Some(function) = functions.find(|function| function.name == entry_point) else {
            return Vec::new();
        };
        let mut inputs = Vec::new();
        for parameter in &function.parameters {
            let ty = self.resolve(&parameter.ty);
            if parameter.location.is_some()
                || parameter.location_expression
                || self.aliases.iter().any(|(name, _)| name == ty)
            {
                inputs.push(parameter);
            } else if let Some(found) = self.find(ty) {
                inputs.extend(
                    found
                        .members
                        .iter()
                        .filter(|member| member.location.is_some() || member.location_expression),
                );
            }
        }
        inputs
    }
}

/// Makes the size of all uniforms a multiple of 16 bytes, which WebGL2 needs, by making the last member of their structs
/// larger. All members stay where they are, and so do all lines. Returns the new source with what the old one declares.
///
/// Structs that only WGSL can measure are left alone, and those that are also in storage buffers, where the size makes a
/// difference for what comes after them. In uniform buffers, whatever follows a struct starts at the next multiple of
/// 16 bytes anyway.
pub fn fill_uniforms(source: &str) -> (Cow<'_, str>, Declarations) {
    let declarations = Declarations::parse(source);
    let in_space = |space: &'static str| {
        let variables = declarations.variables.iter();
        variables.filter(move |variable| variable.address_space == space)
    };
    let mut stored = Vec::new();
    for variable in in_space("storage") {
        declarations.contained(&variable.ty, MAX_DEPTH, &mut stored);
    }
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for variable in in_space("uniform") {
        let found = declarations.find(declarations.resolve(&variable.ty));
        let Some(found) = found.filter(|found| !stored.contains(&found.name.as_str())) else {
            continue;
        };
        let layout = declarations.layout_of_members(found, MAX_DEPTH);
        let (Some((align, start, end)), Some(last)) = (layout, found.attributes.last()) else {
            continue;
        };
        let size = end.next_multiple_of(align);
        if size.is_multiple_of(UNIFORM_UNIT) {
            continue;
        }
        let filled = size.next_multiple_of(UNIFORM_UNIT) - start;
        edits.push(match &last.size {
            Some(own) => (own.place.clone(), filled.to_string()),
            None => (last.start..last.start, format!("@size({filled}) ")),
        });
    }
    if edits.is_empty() {
        return (source.into(), declarations);
    }
    // Several variables can have the same struct.
    edits.sort_by_key(|(place, _)| place.start);
    edits.dedup();
    let mut filled = source.to_owned();
    for (place, text) in edits.into_iter().rev() {
        filled.replace_range(place, &text);
    }
    (filled.into(), declarations)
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
            location_expression: false,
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
                attributes: found.structs[0].attributes.clone(),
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
    fn fragment_outputs_match_naga_by_entry_point_and_location() {
        let source = "
            alias Color = vec4<f32>;
            struct Data {
                @location(2,) tag: vec4u,
                @builtin(frag_depth) depth: f32,
                @location(0) color: Color,
                @location(3) delta: i32,
            }
            alias Output = Data;
            @fragment fn many() -> Output { return Output(); }
            @fragment fn direct() -> @location(0X1u) Color { return Color(); }
            @fragment fn depth() -> @builtin(frag_depth) f32 { return 0.5; }
            @fragment fn empty() {}
        ";
        let declarations = Declarations::parse(source);
        assert_eq!(
            declarations.outputs("many").unwrap(),
            [(2, "vec4u"), (0, "vec4<f32>"), (3, "i32")]
        );
        assert_eq!(declarations.outputs("direct").unwrap(), [(1, "vec4<f32>")]);
        let module = naga::front::wgsl::parse_str(source).unwrap();
        for entry in module.entry_points.iter() {
            let mut locations = vec![];
            let mut add = |binding: &Option<naga::Binding>| {
                if let Some(naga::Binding::Location { location, .. }) = binding {
                    locations.push(*location);
                }
            };
            if let Some(result) = &entry.function.result {
                add(&result.binding);
                if let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner {
                    for member in members {
                        add(&member.binding);
                    }
                }
            }
            let actual = declarations
                .outputs(&entry.name)
                .unwrap()
                .into_iter()
                .map(|(location, _)| location)
                .collect::<Vec<_>>();
            assert_eq!(actual, locations);
        }
    }

    #[test]
    fn location_expressions_are_distinct_from_missing_outputs() {
        let source = "
            const CHANNEL = 1u;
            struct Data { @location(CHANNEL) tag: u32, }
            @fragment fn one() -> @location((1u + 1u)) u32 { return 2u; }
            @fragment fn two() -> Data { return Data(3u); }
            struct Shift { @location(1u << 1u) member: vec4f, }
            @fragment fn three() -> Shift { return Shift(); }
        ";
        let module = naga::front::wgsl::parse_str(source).unwrap();
        let declarations = Declarations::parse(source);
        for entry in &module.entry_points {
            assert!(declarations.outputs(&entry.name).is_none());
        }
    }

    #[test]
    fn a_long_chain_cannot_hide_outputs() {
        let mut source = String::from("struct Data0 { @location(1) tag: vec4u, }");
        for i in 1..=17 {
            source.push_str(&format!("alias Data{i} = Data{};", i - 1));
        }
        source.push_str("@fragment fn f() -> Data17 { return Data17(); }");
        naga::front::wgsl::parse_str(&source).unwrap();
        assert!(Declarations::parse(&source).outputs("f").is_none());
    }

    #[test]
    fn depth_reads_need_a_sampler_in_an_actual_call() {
        let source = "
            /* textureSampleLevel(a, aSampler, xy, 0.) */
            textureSampleLevel(b, wrong, xy, 0.);
            textureSampleLevel(c, cSampler, xy, 0.);
            textureLoad((c), xy, 0);
            var d: texture_2d<f32>;
            textureSampleLevel(d, dSampler, xy, 0.);
            textureDimensions(d);
            textureSampleLevel(g, gSampler, xy, 0.);
            helper(g);
            textureSample(e, eSampler, xy);
            textureSampleLevel(f, fSamplerExtra, xy, 0.);
        ";
        for image in ["a", "b", "c", "f", "g"] {
            assert!(!samples_depth(source, image));
        }
        assert!(samples_depth(source, "d"));
        assert!(samples_depth(source, "e"));
    }

    #[test]
    fn vertex_entry_names_are_exact_outside_comments() {
        let source = "
            // @vertex fn mainVert(@location(9) hidden: vec4f) -> @builtin(position) vec4f {}
            /* @vertex fn mainVert(@location(8) hidden: vec4f) -> @builtin(position) vec4f {} */
            @vertex fn mainVertHelper(@location(3) other: vec4f) -> @builtin(position) vec4f {
                return other;
            }
            struct Input { @location(1) uv: vec2f }
            alias Vertex = Input;
            alias Datum = Vertex;
            @vertex fn mainVert(@location(0) a: vec4f, input: Datum) -> @builtin(position) vec4f {
                return a + vec4f(input.uv,0.,0.);
            }
        ";
        naga::front::wgsl::parse_str(source).unwrap();
        let declarations = Declarations::parse(source);
        assert_eq!(
            declarations.inputs("mainVert"),
            [
                &member("a", "vec4f", Some(0)),
                &member("uv", "vec2f", Some(1))
            ]
        );
        assert_eq!(
            declarations.inputs("mainVertHelper"),
            [&member("other", "vec4f", Some(3))]
        );
        assert!(declarations.inputs("main").is_empty());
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
            struct Apart { a: f32, @align(32) @size(8) b: f32, c: f32 }
            struct Computed { @size(4 * 8) a: f32 }
            alias Number = f32;
            alias Other = Inner;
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
            ("Moved", Some(32)),
            ("Apart", Some(64)),
            ("Computed", None),
            ("Number", Some(4)),
            ("array<Other,2>", Some(64)),
            ("Endless", None),
            ("vec2<f16>", None),
            ("array<f32>", None),
            ("array<vec4f,4294967295>", None),
        ] {
            assert_eq!(found.size_of(ty), size, "{ty}");
        }
    }

    /// The structs of a source as naga sees them: name, size, and where the members are.
    fn structs(source: &str) -> Vec<(String, u32, Vec<u32>)> {
        let module = naga::front::wgsl::parse_str(source).unwrap();
        let types = module.types.iter();
        let structs = types.filter_map(|(_, ty)| match &ty.inner {
            naga::TypeInner::Struct { members, span } => {
                let places = members.iter().map(|member| member.offset);
                Some((ty.name.clone().unwrap(), *span, places.collect()))
            }
            _ => None,
        });
        structs.collect()
    }

    #[test]
    fn uniforms_are_filled_up() {
        // The struct, and its size before and after.
        for (source, before, after) in [
            ("struct S { a: f32 }", 4, 16),
            ("struct S { a: f32, }", 4, 16),
            ("struct S { a: vec2f, b: f32 }", 16, 16),
            ("struct S { a: f32, b: vec2<f32>, c: f32 };", 24, 32),
            ("struct S { a: mat4x4f, b: f32 }", 80, 80),
            ("struct S { a: f32, b: vec3f }", 32, 32),
            ("struct S { a: vec4f }", 16, 16),
            // Own attributes.
            ("struct S { @size(16) a: f32 }", 16, 16),
            ("struct S { @size(24) a: f32 }", 24, 32),
            ("struct S { @align(8) @size(24u) a: f32 }", 24, 32),
            ("struct S { a: f32, @align(8) b: f32 }", 16, 16),
            ("struct S { @size(12) a: f32, @align(8) b: f32 }", 24, 32),
            ("struct S { @align(32) a: f32 }", 32, 32),
            // Arrays and structs at the end.
            ("struct S { a: array<vec4f, 2> }", 32, 32),
            ("struct T { x: f32 } struct S { t: T }", 4, 16),
            (
                "struct T { x: vec3f, y: f32 } struct S { a: vec4f, t: T }",
                32,
                32,
            ),
            (
                "struct T { x: f32, y: f32 } struct S { @size(16) a: f32, t: T }",
                24,
                32,
            ),
            ("alias T = vec2f; struct S { a: T }", 8, 16),
        ] {
            let source = format!(
                "{source}\n@group(0) @binding(0) var<uniform> s: S;\nfn f(s: S) -> S {{ return s; }}"
            );
            let (filled, declarations) = fill_uniforms(&source);
            let find = |source: &str| {
                let found = structs(source).into_iter().find(|(name, ..)| name == "S");
                let (_, size, places) = found.unwrap();
                (size, places)
            };
            let ((old, places), (new, new_places)) = (find(&source), find(&filled));
            assert_eq!((old, new), (before, after), "{source}");
            assert_eq!(places, new_places, "{source}");
            assert_eq!(declarations.size_of("S"), Some(before), "{source}");
            assert_eq!(filled.lines().count(), source.lines().count());
            assert_eq!(before == after, filled == source, "{source}");
            // A second time, there is nothing left to do.
            assert_eq!(fill_uniforms(&filled).0, filled);
        }
    }

    #[test]
    fn only_uniforms_are_filled_up() {
        let uniform = "@group(0) @binding(0) var<uniform> u: S;";
        for source in [
            // Nobody knows how large the first member is here.
            format!("const SIZE = 8; struct S {{ @size(SIZE) a: f32 }} {uniform}"),
            // The places in the other buffer would change.
            format!(
                "struct S {{ a: f32 }} struct T {{ list: array<S, 4> }} {uniform}
                 @group(0) @binding(1) var<storage, read> t: T;"
            ),
            "struct S { a: f32 } var<private> u: S;".to_owned(),
        ] {
            assert_eq!(fill_uniforms(&source).0, source);
        }
        // Other structs with the same one in them keep the places of their members.
        let source = "
            struct S { a: f32 } /* struct S */
            struct T { s: S, @align(16) b: f32 }
            @group(0) @binding(0) var<uniform> s: S; @group(0) @binding(1) var<uniform> again: S;
            @group(0) @binding(2) var<uniform> t: T;";
        let (filled, _) = fill_uniforms(source);
        let expected = [("S", 16, vec![0]), ("T", 32, vec![0, 16])];
        let expected = expected.map(|(name, size, places)| (name.to_owned(), size, places));
        assert_eq!(structs(&filled), expected);
    }

    #[test]
    fn numbers_on_their_own_are_too_small() {
        let found = Declarations::parse("struct S { a: f32 } alias A = S; alias Number = f32;");
        let small = [
            "f32", "Number", "vec3f", "mat3x2f", "vec4f", "mat2x2f", "S", "A", "Unknown",
        ];
        let small = small.map(|ty| found.is_too_small(ty));
        assert_eq!(
            small,
            [true, true, true, true, false, false, false, false, false]
        );
    }

    #[test]
    fn narrow_columns_are_found() {
        let found = Declarations::parse(
            "struct A { a: array<B, 2> } struct B { m: mat3x2<f32> } struct C { m: mat2x3f, v: vec2f }",
        );
        let narrow = ["mat2x2f", "A", "B", "C", "mat3x3f", "vec2f"];
        let narrow = narrow.map(|ty| found.has_narrow_columns(ty));
        assert_eq!(narrow, [true, true, true, false, false, false]);
    }

    /// Sources come from applications, so they can contain anything.
    #[test]
    fn broken_sources_end() {
        let source = "struct A { @location(0) a: vec2<f32, @size(4) @size( b: f32, alias A = A; @group(0) @binding(1) var<uniform> b: C; \
                      fn f(@location(1) x: f32 /* ä */ { } } ) var< fn struct @ @group( 1";
        for (start, _) in source.char_indices() {
            for (end, _) in source.char_indices().filter(|(end, _)| *end >= start) {
                fill_uniforms(&source[start..end]);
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
