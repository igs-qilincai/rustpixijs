//! Measures heap allocations and time per frame.
//!
//!     cargo run --release --bin cost -- <reference dir> <examples dir>

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use rpixi_spine_eval::reference::{Op, Reference, Scenario};
use rpixi_spine_eval::{
    Candidate, YDown, chine::Chine, spine_runtime::SpineRuntime, spine2d::Spine2d,
};

struct Counting;

static COUNT: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        BYTES.fetch_add(size, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const WARM_UP: u32 = 600;
const FRAMES: u32 = 3000;
const RIGS: [(&str, &str, &str); 6] = [
    ("spineboy/export/spineboy-pro", "", "run"),
    ("tank/export/tank-pro", "", "drive"),
    (
        "mix-and-match/export/mix-and-match-pro",
        "full-skins/girl",
        "walk",
    ),
    ("7-anticipation/export/sack-pro", "", "cape-follow-example"),
    ("diamond/export/diamond-pro", "", "idle-rotating"),
    ("coin/export/coin-pro", "", "animation"),
];

fn measure<C: Candidate>(reference: &Reference) {
    for (rig, skin, animation) in RIGS {
        let id = format!("{rig}.skel");
        let atlas = &reference
            .rigs
            .iter()
            .find(|r| r.id == id)
            .expect("rig")
            .atlas;
        let atlas = String::from_utf8(reference.read(atlas).expect("atlas")).expect("atlas");
        let data = C::load(&atlas, &reference.read(&id).expect("skel"), true).expect("loads");
        let mut scenario = Scenario::default();
        scenario
            .skins
            .extend((!skin.is_empty()).then(|| skin.to_owned()));
        let mut candidate = C::start(&data, &scenario, YDown::Native).expect("starts");
        let op = Op {
            op: "set".into(),
            name: animation.into(),
            looping: true,
            ..Op::default()
        };
        candidate.command(&op).expect("plays");
        let mut vertices = 0;
        let mut events = Vec::with_capacity(4096);
        for _ in 0..WARM_UP {
            candidate.step(1.0 / 60.0, [0.0; 2]);
            candidate.events(0, &mut events);
            candidate.draw();
        }
        events.clear();
        let (mut pose, mut draw) = ([0usize; 2], [0usize; 2]);
        let (mut pose_time, mut draw_time) = (0.0, 0.0);
        for _ in 0..FRAMES {
            let start = (COUNT.load(Relaxed), BYTES.load(Relaxed), Instant::now());
            candidate.step(1.0 / 60.0, [0.0; 2]);
            let middle = (COUNT.load(Relaxed), BYTES.load(Relaxed), Instant::now());
            vertices += candidate.draw();
            let end = (COUNT.load(Relaxed), BYTES.load(Relaxed), Instant::now());
            pose = [pose[0] + middle.0 - start.0, pose[1] + middle.1 - start.1];
            draw = [draw[0] + end.0 - middle.0, draw[1] + end.1 - middle.1];
            pose_time += (middle.2 - start.2).as_secs_f64();
            draw_time += (end.2 - middle.2).as_secs_f64();
            // Outside the counted span: the harness copies events into its own strings.
            candidate.events(0, &mut events);
            events.clear();
        }
        let per = |n: usize| n as f64 / f64::from(FRAMES);
        println!(
            "| {} | {} {animation} | {:.0} | {:.2} / {:.0} | {:.2} / {:.0} | {:.1} | {:.1} |",
            C::NAME,
            rig.rsplit('/').next().unwrap_or(rig),
            per(vertices),
            per(pose[0]),
            per(pose[1]),
            per(draw[0]),
            per(draw[1]),
            pose_time * 1e6 / f64::from(FRAMES),
            draw_time * 1e6 / f64::from(FRAMES),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, examples] = args.as_slice() else {
        eprintln!("usage: cost <reference dir> <examples dir>");
        std::process::exit(2);
    };
    let reference = Reference::open(Path::new(root), Path::new(examples))
        .expect("reference data; run reference/generate.mjs first");
    println!(
        "| crate | rig, animation | vertices | pose: allocations / bytes | draw data: allocations / bytes | pose us | draw data us |"
    );
    println!("|---|---|---|---|---|---|---|");
    measure::<Spine2d>(&reference);
    measure::<SpineRuntime>(&reference);
    measure::<Chine>(&reference);
}
