"""Run from this directory with FFmpeg 9.0.1 to reproduce both silent VideoSource test files.

The three 16 by 16 images are solid red, green and blue. Each is a keyframe
lasting half a second. The RGB values below are the entire input.
Convert the RGB input to limited-range BT.709 YUV and label that matrix
explicitly. An untagged clip can be decoded with a different matrix.
"""

import subprocess

frames = b"".join(bytes(rgb) * 256 for rgb in [(255, 0, 0), (0, 255, 0), (0, 0, 255)])
options = [
    "ffmpeg", "-nostdin", "-loglevel", "error", "-y",
    "-f", "rawvideo", "-pixel_format", "rgb24", "-video_size", "16x16",
    "-framerate", "2", "-i", "pipe:0", "-an", "-sn", "-dn",
    "-map_metadata", "-1", "-metadata:s:v:0", "encoder=",
    "-fflags", "+bitexact", "-flags:v", "+bitexact",
    "-threads", "1", "-g", "1", "-pix_fmt", "yuv420p",
    "-vf", "scale=out_color_matrix=bt709:out_range=tv,"
    "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv",
]
mp4 = [
    "-codec:v", "libx264", "-profile:v", "baseline", "-crf", "8",
    "-bsf:v", "filter_units=remove_types=6", "-movflags", "faststart",
    "-empty_hdlr_name", "1", "-write_btrt", "0",
]
webm = ["-codec:v", "libvpx-vp9", "-lossless", "1"]

for name, codec in [("cards.mp4", mp4), ("cards.webm", webm)]:
    subprocess.run([*options, *codec, name], input=frames, check=True)
    decoded = subprocess.check_output([
        "ffmpeg", "-v", "error", "-threads", "1", "-i", name,
        "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1",
    ])
    assert len(decoded) == len(frames)
    assert max(abs(a - b) for a, b in zip(frames, decoded)) <= 3
