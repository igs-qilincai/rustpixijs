use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::WindowOptions;

use super::{Playback, options, start};

const USAGE: &str = "Supply your own Spine 4.3 export and its atlas. Run spine-player FILE.skel|FILE.json FILE.atlas [ANIMATION] [--skin NAME] [--frames COUNT]";

fn parse(mut args: impl Iterator<Item = String>) -> Result<Playback, &'static str> {
    let mut playback = Playback {
        skeleton: args.next().ok_or(USAGE)?,
        atlas: args.next().ok_or(USAGE)?,
        animation: None,
        skin: None,
        frames: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--skin" if playback.skin.is_none() => playback.skin = Some(args.next().ok_or(USAGE)?),
            "--frames" if playback.frames.is_none() => {
                playback.frames = Some(args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?);
            }
            name if !name.starts_with("--") && playback.animation.is_none() => {
                playback.animation = Some(arg)
            }
            _ => return Err(USAGE),
        }
    }
    Ok(playback)
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let playback = parse(std::env::args().skip(1))?;
    for path in [&playback.skeleton, &playback.atlas] {
        if !std::path::Path::new(path).is_file() {
            return Err(format!("Missing file {path:?}. {USAGE}").into());
        }
    }
    let window = WindowOptions {
        title: "rpixi · Spine 4.3".into(),
        app: options(),
    };
    let error = Rc::new(Cell::new(None));
    let failure = Rc::clone(&error);
    rpixi::app::run(window, move |cx| {
        start(cx, playback, move |result| match result {
            Ok(name) => println!("Playing {name}"),
            Err(message) => failure.set(Some(message)),
        });
    })?;
    if let Some(message) = error.take() {
        return Err(message.into());
    }
    Ok(())
}

#[test]
fn parse_export_and_playback_options() {
    let parse = |args: &str| parse(args.split_whitespace().map(str::to_owned));
    let playback = parse("hero.skel hero.atlas walk --skin coat --frames 2").unwrap();
    assert_eq!(playback.skeleton, "hero.skel");
    assert_eq!(playback.atlas, "hero.atlas");
    assert_eq!(playback.animation.as_deref(), Some("walk"));
    assert_eq!(playback.skin.as_deref(), Some("coat"));
    assert_eq!(playback.frames.unwrap().get(), 2);
    assert!(parse("hero.json hero.atlas").unwrap().animation.is_none());
    for args in [
        "hero.skel",
        "a b walk jump",
        "a b --frames 0",
        "a b --skin",
        "a b --frames 2 --frames 1",
    ] {
        assert!(parse(args).is_err(), "{args}");
    }
}
