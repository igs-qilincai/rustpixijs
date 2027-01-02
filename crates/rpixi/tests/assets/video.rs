use rpixi::assets::VideoSource;
use rpixi_core::interface::{TextureContent, TextureLibrary};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_size_change_updates_the_same_texture_and_bad_frames_leave_it_intact() {
    let mut textures = TextureLibrary::default();
    let mut other = TextureLibrary::default();
    let video = VideoSource::from_rgba(&mut textures, 1, 1, vec![255, 0, 0, 255]).unwrap();
    let sentinel = VideoSource::from_rgba(&mut other, 1, 1, vec![0, 0, 255, 255]).unwrap();
    let handle = video.texture();
    let initial = textures.get(handle.source()).unwrap().revision();
    let pixels = [0, 255, 0, 255].repeat(6);
    video.upload(&mut textures, 3, 2, pixels.clone()).unwrap();
    let after = textures.get(handle.source()).unwrap().revision();
    assert_ne!(initial, after);
    assert!(handle.same_as(&video.texture()));
    assert_eq!(textures.len(), 1);
    assert!(video.upload(&mut textures, 0, 0, vec![]).is_err());
    assert!(video.upload(&mut textures, u32::MAX, 1, vec![]).is_err());
    assert!(video.upload(&mut textures, 2, 2, vec![1, 2]).is_err());
    assert!(video.upload(&mut other, 1, 1, vec![1; 4]).is_err());
    video.destroy(&mut other);
    assert!(video.is_valid());
    assert!(other.contains(sentinel.texture().source()));
    assert_eq!((video.width(), video.height()), (3., 2.));
    let frame = textures.get(handle.source()).unwrap();
    assert_eq!(frame.revision(), after);
    assert_eq!(frame.content(), &TextureContent::Pixels(vec![pixels]));
    video.destroy(&mut textures);
    video.destroy(&mut textures);
    assert!(textures.is_empty());
    assert!(!video.is_valid());
    assert!(video.upload(&mut textures, 1, 1, vec![1; 4]).is_err());
}

#[cfg(target_arch = "wasm32")]
mod web;
