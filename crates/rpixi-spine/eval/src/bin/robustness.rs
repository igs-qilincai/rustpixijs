//! Feeds wrong versions, truncated files and random corruption to every candidate and then plays whatever loads.
//!
//!     cargo run --release --bin robustness -- <reference dir> <examples dir> [cases per mutation and rig]
//!
//! Cases run in child processes so that hangs, stack overflows and runaway allocation are caught as well.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use rpixi_spine_eval::reference::{Op, Reference, Scenario};
use rpixi_spine_eval::{
    Candidate, YDown, chine::Chine, spine_runtime::SpineRuntime, spine2d::Spine2d,
};
use serde_json::Value;

const MEMORY_LIMIT: usize = 1 << 30;
const CASE_LIMIT: Duration = Duration::from_secs(10);
const RIGS: [&str; 9] = [
    "spineboy/export/spineboy-pro",
    "tank/export/tank-pro",
    "diamond/export/diamond-pro",
    "coin/export/coin-pro",
    "vine/export/vine-pro",
    "mix-and-match/export/mix-and-match-pro",
    "goblins/export/goblins-pro",
    "stretchyman/export/stretchyman-pro",
    "7-anticipation/export/sack-pro",
];
const MUTATIONS: [&str; 6] = [
    "truncated",
    "bit flips",
    "byte runs",
    "splices",
    "structured",
    "atlas",
];

/// Refuses to grow past the limit, which aborts the process with an allocation error.
struct Capped;

static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size() > MEMORY_LIMIT {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Capped = Capped;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate_bytes(bytes: &mut Vec<u8>, mutation: &str, seed: usize, cases: usize) {
    let mut random = Random(seed as u64);
    let len = bytes.len();
    match mutation {
        // The first third walks the header byte by byte, the rest is spread over the file.
        "truncated" => bytes.truncate(if seed < cases / 3 {
            seed
        } else {
            seed * len / cases
        }),
        "bit flips" => {
            for _ in 0..=random.below(4) {
                let at = random.below(len);
                bytes[at] ^= 1 << random.below(8);
            }
        }
        "byte runs" => {
            let at = random.below(len);
            let end = (at + 1 + random.below(16)).min(len);
            let fill = [0x00, 0xff, 0x7f, 0x80][random.below(4)];
            for b in &mut bytes[at..end] {
                *b = if random.below(3) == 0 {
                    random.next() as u8
                } else {
                    fill
                };
            }
        }
        _ => {
            let (from, count) = (random.below(len), 1 + random.below(256));
            let chunk = bytes[from..(from + count).min(len)].to_vec();
            let at = random.below(len);
            let end = if random.below(2) == 0 {
                at
            } else {
                (at + chunk.len()).min(len)
            };
            bytes.splice(at..end, chunk);
        }
    }
}

fn count_nodes(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(count_nodes).sum(),
        Value::Object(map) => map.values().map(count_nodes).sum(),
        _ => 0,
    }
}

fn mutate_node(value: &mut Value, target: &mut usize, random: &mut Random) -> bool {
    if *target == 0 {
        let junk = [
            Value::Null,
            Value::from(-1),
            Value::from(0),
            Value::from(1e30),
            Value::from(i64::MAX),
            Value::from(4_294_967_295u32),
            Value::from(65_536),
            Value::from(""),
            Value::from("no such name"),
            Value::from(true),
            Value::Array(vec![]),
            Value::Object(Default::default()),
        ];
        match value {
            Value::Array(items) if random.below(2) == 0 && !items.is_empty() => {
                let i = random.below(items.len());
                if random.below(2) == 0 {
                    drop(items.remove(i))
                } else {
                    items.push(items[i].clone())
                }
            }
            Value::Object(map) if random.below(2) == 0 && !map.is_empty() => {
                let key = map
                    .keys()
                    .nth(random.below(map.len()))
                    .cloned()
                    .unwrap_or_default();
                map.remove(&key);
            }
            _ => *value = junk[random.below(junk.len())].clone(),
        }
        return true;
    }
    *target -= 1;
    match value {
        Value::Array(items) => items.iter_mut().any(|v| mutate_node(v, target, random)),
        Value::Object(map) => map.values_mut().any(|v| mutate_node(v, target, random)),
        _ => false,
    }
}

struct Inputs {
    atlas: String,
    skel: Vec<u8>,
    json: Vec<u8>,
    animations: Vec<String>,
    skins: Vec<String>,
}

impl Inputs {
    fn open(reference: &Reference, rig: &str) -> Self {
        let id = format!("{rig}.skel");
        let atlas = &reference
            .rigs
            .iter()
            .find(|r| r.id == id)
            .expect("rig")
            .atlas;
        let json = reference.read(&format!("{rig}.json")).expect("json");
        let value: Value = serde_json::from_slice(&json).expect("json");
        Self {
            atlas: String::from_utf8(reference.read(atlas).expect("atlas")).expect("atlas"),
            skel: reference.read(&id).expect("skel"),
            animations: value["animations"]
                .as_object()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default(),
            skins: value["skins"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["name"].as_str().map(str::to_owned))
                .collect(),
            json,
        }
    }

    fn case(&self, mutation: &str, binary: bool, seed: usize, cases: usize) -> (String, Vec<u8>) {
        let mut bytes = if binary {
            self.skel.clone()
        } else {
            self.json.clone()
        };
        match mutation {
            "atlas" => {
                let mut atlas = self.atlas.clone().into_bytes();
                let kind = MUTATIONS[seed % 4];
                mutate_bytes(&mut atlas, kind, seed, cases);
                return (String::from_utf8_lossy(&atlas).into_owned(), bytes);
            }
            "structured" => {
                let mut value: Value = serde_json::from_slice(&bytes).expect("json");
                let mut random = Random(seed as u64);
                let nodes = count_nodes(&value);
                for _ in 0..=random.below(3) {
                    let mut target = random.below(nodes);
                    mutate_node(&mut value, &mut target, &mut random);
                }
                bytes = serde_json::to_vec(&value).expect("json");
            }
            _ => mutate_bytes(&mut bytes, mutation, seed, cases),
        }
        (self.atlas.clone(), bytes)
    }
}

fn run<C: Candidate>(
    atlas: &str,
    bytes: &[u8],
    binary: bool,
    inputs: &Inputs,
    seed: usize,
) -> &'static str {
    let data = match catch_unwind(AssertUnwindSafe(|| C::load(atlas, bytes, binary))) {
        Err(_) => return "panic while loading",
        Ok(Err(_)) => return "rejected",
        Ok(Ok(data)) => data,
    };
    let played = catch_unwind(AssertUnwindSafe(|| {
        for i in 0..2 {
            let pick = |names: &[String]| names.get((seed + i) % names.len().max(1)).cloned();
            let mut scenario = Scenario::default();
            scenario.skins.extend(pick(&inputs.skins));
            if C::start(&data, &scenario, YDown::Native).is_err() {
                scenario.skins.clear();
            }
            let Ok(mut candidate) = C::start(&data, &scenario, YDown::Native) else {
                return;
            };
            if let Some(name) = pick(&inputs.animations) {
                let _ = candidate.command(&Op {
                    op: "set".into(),
                    name,
                    looping: true,
                    ..Op::default()
                });
            }
            for _ in 0..12 {
                candidate.step(0.11, [1.0, 0.0]);
                candidate.events(0, &mut Vec::new());
                candidate.frame();
            }
        }
    }));
    if played.is_ok() {
        "loaded and played"
    } else {
        "panic while playing"
    }
}

fn dispatch(
    crate_name: &str,
    atlas: &str,
    bytes: &[u8],
    binary: bool,
    inputs: &Inputs,
    seed: usize,
) -> &'static str {
    match crate_name {
        "spine2d" => run::<Spine2d>(atlas, bytes, binary, inputs, seed),
        "spine_runtime" => run::<SpineRuntime>(atlas, bytes, binary, inputs, seed),
        _ => run::<Chine>(atlas, bytes, binary, inputs, seed),
    }
}

/// Runs cases from `first` on and prints one outcome per line.
fn worker(reference: &Reference, args: &[String]) {
    let [crate_name, rig, mutation, format, cases, first] = args else {
        panic!("worker arguments")
    };
    let (cases, first): (usize, usize) =
        (cases.parse().expect("cases"), first.parse().expect("first"));
    std::panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let place = place
            .rsplit_once("/registry/src/")
            .map_or(place.clone(), |(_, p)| {
                p.split_once('/').map_or(p, |(_, p)| p).to_owned()
            });
        eprintln!("panic at {place}: {}", info.payload_as_str().unwrap_or("?"));
    }));
    let inputs = Inputs::open(reference, rig);
    let binary = format == "skel";
    for seed in first..cases {
        let (atlas, bytes) = inputs.case(mutation, binary, seed, cases);
        println!(
            "{}",
            dispatch(crate_name, &atlas, &bytes, binary, &inputs, seed)
        );
        let _ = std::io::stdout().flush();
    }
}

#[derive(Default)]
struct Tally {
    outcomes: BTreeMap<String, usize>,
    /// Count and first message by source location.
    panics: BTreeMap<String, (usize, String)>,
    fatal: Vec<String>,
}

fn supervise(
    paths: &[String],
    crate_name: &str,
    rig: &str,
    mutation: &str,
    format: &str,
    cases: usize,
) -> Tally {
    let mut tally = Tally::default();
    let mut next = 0;
    while next < cases {
        let mut child = Command::new(std::env::current_exe().expect("own path"))
            .args(paths)
            .args([
                "--worker",
                crate_name,
                rig,
                mutation,
                format,
                &cases.to_string(),
                &next.to_string(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("worker");
        let (send, receive) = channel();
        let stdout = child.stdout.take().expect("stdout");
        std::thread::spawn(move || {
            BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
                .for_each(|l| drop(send.send(l)))
        });
        let mut stderr = child.stderr.take().expect("stderr");
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stderr.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });
        let hung = loop {
            match receive.recv_timeout(CASE_LIMIT) {
                Ok(outcome) => {
                    *tally.outcomes.entry(outcome).or_default() += 1;
                    next += 1;
                }
                Err(RecvTimeoutError::Timeout) => break true,
                Err(RecvTimeoutError::Disconnected) => break false,
            }
        };
        if hung {
            let _ = child.kill();
        }
        let status = child.wait().expect("worker status");
        let errors = errors.join().unwrap_or_default();
        for line in errors.lines().filter(|l| l.starts_with("panic at")) {
            let (place, message) = line.split_once(": ").unwrap_or((line, ""));
            let site = tally
                .panics
                .entry(place.to_owned())
                .or_insert_with(|| (0, message.chars().take(90).collect()));
            site.0 += 1;
        }
        if next < cases {
            let why = if hung {
                "hang".to_owned()
            } else {
                format!("{status}, {}", errors.lines().last().unwrap_or(""))
            };
            *tally
                .outcomes
                .entry(if hung { "hang" } else { "process died" }.to_owned())
                .or_default() += 1;
            tally
                .fatal
                .push(format!("{rig}.{format} {mutation} seed {next}: {why}"));
            next += 1;
        }
    }
    tally
}

fn versions(reference: &Reference) {
    println!("\n## Versions\n\n| input | spine2d | spine_runtime | chine |\n|---|---|---|---|");
    let inputs = Inputs::open(reference, RIGS[0]);
    let atlas = &inputs.atlas;
    let found = b"4.3.75-beta";
    let at = inputs
        .skel
        .windows(found.len())
        .position(|w| w == found)
        .expect("version string");
    let mut cases = Vec::new();
    for version in [
        "4.3.75-beta",
        "4.2.43-beta",
        "4.4.00-beta",
        "4.30.0-beta",
        "3.8.99-beta",
    ] {
        let mut skel = inputs.skel.clone();
        skel[at..at + found.len()].copy_from_slice(version.as_bytes());
        cases.push((format!(".skel {version}"), atlas.clone(), skel, true));
    }
    let mut skel = inputs.skel.clone();
    // A string length of 1 is the empty string.
    skel.splice(at - 1..at + found.len(), [1]);
    cases.push((".skel empty version".into(), atlas.clone(), skel, true));
    let json: Value = serde_json::from_slice(&inputs.json).expect("json");
    for version in [
        Some("4.3.75-beta"),
        Some("4.2.43"),
        Some("4.4.00"),
        Some("4.30.0"),
        Some("3.8.99"),
        Some(""),
        None,
    ] {
        let mut json = json.clone();
        match version {
            Some(version) => json["skeleton"]["spine"] = version.into(),
            None => drop(
                json["skeleton"]
                    .as_object_mut()
                    .expect("skeleton")
                    .remove("spine"),
            ),
        }
        let label = version.map_or("no version".into(), |v| {
            if v.is_empty() {
                "empty version".into()
            } else {
                v.to_owned()
            }
        });
        cases.push((
            format!(".json {label}"),
            atlas.clone(),
            serde_json::to_vec(&json).expect("json"),
            false,
        ));
    }
    let read = |name: &str| reference.read(&format!("spine-unity/whirlyblendmodes/import/{name}"));
    if let (Ok(json), Ok(atlas)) = (
        read("whirlyblendmodes.json"),
        read("whirlyblendmodes.atlas.txt"),
    ) {
        cases.push((
            ".json real 3.7 export".into(),
            String::from_utf8_lossy(&atlas).into_owned(),
            json,
            false,
        ));
    } else {
        println!("(the 3.7 export is missing and was not tried)");
    }
    for (label, atlas, bytes, binary) in cases {
        let verdict = |r: Result<Result<(), String>, Box<dyn std::any::Any + Send>>| match r {
            Ok(Ok(())) => "accepted".to_owned(),
            Ok(Err(error)) => format!("error: {error}"),
            Err(_) => "panic".to_owned(),
        };
        println!(
            "| {label} | {} | {} | {} |",
            verdict(catch_unwind(
                || Spine2d::load(&atlas, &bytes, binary).map(drop)
            )),
            verdict(catch_unwind(
                || SpineRuntime::load(&atlas, &bytes, binary).map(drop)
            )),
            verdict(catch_unwind(
                || Chine::load(&atlas, &bytes, binary).map(drop)
            )),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, examples, rest @ ..] = args.as_slice() else {
        eprintln!("usage: robustness <reference dir> <examples dir> [cases per mutation and rig]");
        std::process::exit(2);
    };
    let reference = Reference::open(Path::new(root), Path::new(examples))
        .expect("reference data; run reference/generate.mjs first");
    if let ["--worker", ..] = rest
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        return worker(&reference, &rest[1..]);
    }
    let cases = rest.first().and_then(|n| n.parse().ok()).unwrap_or(600);
    versions(&reference);
    for crate_name in ["spine2d", "spine_runtime", "chine"] {
        println!(
            "\n## {crate_name}: {cases} cases per row and rig, {} rigs\n",
            RIGS.len()
        );
        let mut total = Tally::default();
        for (format, mutation) in ["skel", "json"]
            .into_iter()
            .flat_map(|f| MUTATIONS.map(|m| (f, m)))
        {
            if (format == "skel" && mutation == "structured")
                || (format == "json" && mutation == "atlas")
            {
                continue;
            }
            let mut row = BTreeMap::<String, usize>::new();
            let tallies = std::thread::scope(|scope| {
                let handles = RIGS.map(|rig| {
                    scope.spawn(move || {
                        supervise(
                            &args_of(root, examples),
                            crate_name,
                            rig,
                            mutation,
                            format,
                            cases,
                        )
                    })
                });
                handles.map(|h| h.join().expect("supervisor"))
            });
            for tally in tallies {
                for (k, v) in tally.outcomes {
                    *row.entry(k).or_default() += v;
                }
                for (place, (count, message)) in tally.panics {
                    total.panics.entry(place).or_insert((0, message)).0 += count;
                }
                total.fatal.extend(tally.fatal);
            }
            println!(".{format} {mutation}: {row:?}");
        }
        println!("\npanic sites: {}", total.panics.len());
        let mut sites: Vec<_> = total.panics.into_iter().collect();
        sites.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
        for (place, (count, message)) in sites.iter().take(40) {
            println!("  {count} x {place}: {message}");
        }
        println!("hangs and process deaths: {}", total.fatal.len());
        for line in total.fatal.iter().take(30) {
            println!("  {line}");
        }
    }
}

fn args_of(root: &str, examples: &str) -> [String; 2] {
    [root.to_owned(), examples.to_owned()]
}
