use gif::{DisposalMethod, Encoder, Frame};

// Four palette entries, transparent black followed by red, green and blue.
pub const PALETTE: [u8; 12] = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];

pub fn patches() -> Vec<u8> {
    use DisposalMethod::{Any, Background, Keep, Previous};
    let mut bytes = Vec::new();
    {
        let mut encoder = Encoder::new(&mut bytes, 3, 2, &PALETTE).unwrap();
        let mut write = |left, top, width, height, indices: &[u8], delay, dispose| {
            let mut frame = Frame::from_indexed_pixels(width, height, indices, Some(0));
            frame.left = left;
            frame.top = top;
            frame.delay = delay;
            frame.dispose = dispose;
            encoder.write_frame(&frame).unwrap();
        };
        write(0, 0, 3, 2, &[1, 1, 1, 0, 0, 1], 4, Keep);
        write(1, 0, 2, 2, &[0, 2, 2, 0], 2, Previous);
        write(0, 1, 2, 1, &[3, 0], 3, Background);
        write(2, 1, 1, 1, &[2], 0, Any);
        write(0, 0, 1, 1, &[1], 1, Keep);
    }
    bytes
}
