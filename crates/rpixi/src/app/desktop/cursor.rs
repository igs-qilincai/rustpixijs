use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rpixi_core::interface::{AlphaMode, Texture, TextureContent, TextureFormat, TextureLibrary};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, CustomCursor, CustomCursorSource, Window};

use crate::app::Context;
use crate::events::CursorStyle;

/// One of the values that are separated by commas.
#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Image(Image),
    Icon(CursorIcon),
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Image {
    url: String,
    /// The pixel that points at something.
    hotspot: (u16, u16),
}

enum Loaded {
    Waiting,
    Arrived(CustomCursorSource),
    Ready(CustomCursor),
    Failed,
}

/// Shows the cursor in a window.
#[derive(Default)]
pub(super) struct WindowCursor {
    choices: Vec<Choice>,
    images: Rc<RefCell<HashMap<Image, Loaded>>>,
    shown: Option<Choice>,
}

impl WindowCursor {
    /// Starts loading what is missing, and shows the next choice until then.
    pub fn set(&mut self, cx: &mut Context<'_>, style: &CursorStyle) {
        let css = match style {
            CursorStyle::Css(css) => css,
            CursorStyle::Properties(properties) => {
                let cursor = properties.iter().find(|(name, _)| name == "cursor");
                let Some((_, css)) = cursor else {
                    return;
                };
                css
            }
            CursorStyle::Call(_) => return,
        };
        self.choices = parse(css);
        for choice in &self.choices {
            let Choice::Image(image) = choice else {
                continue;
            };
            if self.images.borrow().contains_key(image) {
                continue;
            }
            self.images
                .borrow_mut()
                .insert(image.clone(), Loaded::Waiting);
            let (image, images) = (image.clone(), Rc::clone(&self.images));
            let texture = cx.app.assets.load::<Texture>(&image.url);
            cx.spawn(texture, move |cx, texture| {
                let source = match texture {
                    Ok(texture) => read(&cx.scene.textures, &texture, image.hotspot),
                    Err(error) => {
                        log::warn!("{error}");
                        None
                    }
                };
                let loaded = source.map_or(Loaded::Failed, Loaded::Arrived);
                images.borrow_mut().insert(image, loaded);
            });
        }
    }

    /// Changes the window if something else has to be shown.
    pub fn update(&mut self, event_loop: &ActiveEventLoop, window: &Window) {
        let mut images = self.images.borrow_mut();
        for choice in &self.choices {
            let Choice::Image(image) = choice else {
                if self.shown.as_ref() != Some(choice) {
                    window.set_cursor_visible(*choice != Choice::Hidden);
                    if let Choice::Icon(icon) = choice {
                        window.set_cursor(*icon);
                    }
                    self.shown = Some(choice.clone());
                }
                return;
            };
            let Some(loaded) = images.get_mut(image) else {
                continue;
            };
            if let Loaded::Arrived(_) = loaded
                && let Loaded::Arrived(source) = std::mem::replace(loaded, Loaded::Failed)
            {
                *loaded = Loaded::Ready(event_loop.create_custom_cursor(source));
            }
            if let Loaded::Ready(cursor) = loaded {
                if self.shown.as_ref() != Some(choice) {
                    window.set_cursor_visible(true);
                    window.set_cursor(cursor.clone());
                    self.shown = Some(choice.clone());
                }
                return;
            }
        }
    }
}

/// The pixels of a whole texture, if it is a simple one.
fn read(
    textures: &TextureLibrary,
    texture: &Texture,
    (x, y): (u16, u16),
) -> Option<CustomCursorSource> {
    let source = textures.get(texture.source())?;
    let descriptor = source.descriptor();
    let TextureContent::Pixels(levels) = source.content() else {
        return None;
    };
    if descriptor.format != TextureFormat::Rgba8Unorm {
        return None;
    }
    let mut pixels = levels.first()?.clone();
    if descriptor.alpha_mode == AlphaMode::Premultiplied {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]).max(1);
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let (width, height) = (descriptor.width.try_into(), descriptor.height.try_into());
    let result = CustomCursor::from_rgba(pixels, width.ok()?, height.ok()?, x, y);
    result.inspect_err(|error| log::warn!("{error}")).ok()
}

/// Reads a value of `cursor` in CSS. What is not understood is left out, and the arrow is always the last choice.
fn parse(css: &str) -> Vec<Choice> {
    let mut choices: Vec<_> = split(css).filter_map(parse_choice).collect();
    choices.push(Choice::Icon(CursorIcon::Default));
    choices
}

/// At the commas outside of quotation marks and brackets.
fn split(css: &str) -> impl Iterator<Item = &str> {
    let (mut quote, mut depth) = (None, 0_usize);
    css.split(move |character| {
        match (quote, character) {
            (Some(open), _) if open == character => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(character),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ',') => return depth == 0,
            _ => {}
        }
        false
    })
}

fn parse_choice(css: &str) -> Option<Choice> {
    let css = css.trim();
    if let Some(image) = css.strip_prefix("url(") {
        let end = match image.trim_start().chars().next()? {
            quote @ ('"' | '\'') => {
                let start = image.find(quote)? + 1;
                let length = image.get(start..)?.find(quote)?;
                start + length + image.get(start + length..)?.find(')')?
            }
            _ => image.find(')')?,
        };
        let url = image.get(..end)?.trim();
        let url = url.trim_matches(|character| matches!(character, '"' | '\''));
        let mut numbers = image.get(end + 1..)?.split_whitespace().map(str::parse);
        let mut number = || numbers.next().and_then(Result::ok).unwrap_or(0.0_f32) as u16;
        return Some(Choice::Image(Image {
            url: url.to_owned(),
            hotspot: (number(), number()),
        }));
    }
    match css {
        "none" => Some(Choice::Hidden),
        "auto" | "inherit" | "initial" | "unset" => Some(Choice::Icon(CursorIcon::Default)),
        name => name.parse().ok().map(Choice::Icon),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(url: &str, hotspot: (u16, u16)) -> Choice {
        Choice::Image(Image {
            url: url.to_owned(),
            hotspot,
        })
    }

    #[test]
    fn values_of_css_are_understood() {
        const ARROW: Choice = Choice::Icon(CursorIcon::Default);
        let cases = [
            ("pointer", vec![Choice::Icon(CursorIcon::Pointer), ARROW]),
            ("inherit", vec![ARROW, ARROW]),
            ("none", vec![Choice::Hidden, ARROW]),
            ("", vec![ARROW]),
            ("nonsense", vec![ARROW]),
            (
                "url('https://example.com/a,b(1).png'),auto",
                vec![
                    image("https://example.com/a,b(1).png", (0, 0)),
                    ARROW,
                    ARROW,
                ],
            ),
            (
                "url( \"a.png\" ) 4 7.5, url(b.png), zoom-in",
                vec![
                    image("a.png", (4, 7)),
                    image("b.png", (0, 0)),
                    Choice::Icon(CursorIcon::ZoomIn),
                    ARROW,
                ],
            ),
            (
                "url(data:image/png;base64,AAAA) -3 x",
                vec![image("data:image/png;base64,AAAA", (0, 0)), ARROW],
            ),
            ("url('a.png", vec![ARROW]),
            ("url(", vec![ARROW]),
        ];
        for (css, expected) in cases {
            assert_eq!(parse(css), expected, "{css}");
        }
    }
}
