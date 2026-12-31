//! Compares every candidate with the poses, draw data and events recorded from the official runtime.
//!
//!     cargo run --release --bin compare -- <reference dir> <examples dir> [--worst N] [--explain "<rig> [<group>] <label>"]

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::OnceLock;

use rpixi_spine_eval::reference::{Frame, LoggedEvent, Part, Reference, Scenario};
use rpixi_spine_eval::{
    Candidate, YDown, chine::Chine, spine_runtime::SpineRuntime, spine2d::Spine2d,
};

/// Scenario name to print every difference of, from `--explain`.
static EXPLAIN: OnceLock<String> = OnceLock::new();

/// Largest accepted color error, one step of an 8-bit channel.
const COLOR_LIMIT: f32 = 1.0 / 255.0;
/// Largest accepted texture coordinate error, a tenth of a texel on a 512 page.
const UV_LIMIT: f32 = 0.1 / 512.0;
/// Largest accepted position error in skeleton units, which are pixels at scale 1.
const POSITION_LIMIT: f32 = 0.05;

#[derive(Default)]
struct Errors(Vec<f32>);

impl Errors {
    fn push(&mut self, actual: &[f32], expected: &[f32]) -> f32 {
        let error = actual
            .iter()
            .zip(expected)
            .map(|(a, e)| (a - e).abs())
            .fold(0.0, |m, e| if e >= m || e.is_nan() { e } else { m });
        let error = if error.is_nan() { f32::INFINITY } else { error };
        self.0.push(error);
        error
    }

    fn max_since(&self, start: usize) -> f32 {
        self.0[start..].iter().copied().fold(0.0, f32::max)
    }

    fn row(&mut self) -> String {
        if self.0.is_empty() {
            return "- | - | - | -".into();
        }
        self.0.sort_by(f32::total_cmp);
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q) as usize];
        let mean = self.0.iter().map(|&e| f64::from(e)).sum::<f64>() / self.0.len() as f64;
        format!(
            "{} | {mean:.2e} | {:.2e} | {:.2e}",
            self.0.len(),
            at(0.999),
            at(1.0)
        )
    }
}

#[derive(Default)]
struct Totals {
    scenarios: usize,
    unsupported: BTreeMap<String, usize>,
    panics: Vec<String>,
    frames: usize,
    active_bones: usize,
    draw_order: usize,
    attachments: usize,
    dark_presence: usize,
    sequences: usize,
    part_list: usize,
    page_or_blend: usize,
    parts: usize,
    parts_reindexed: usize,
    parts_topology: usize,
    boxes: usize,
    boxes_seen: usize,
    events: usize,
    event_scenarios: usize,
    failed: usize,
    wrong_color: usize,
    wrong_uv: usize,
    bone_position: Errors,
    bone_matrix: Errors,
    slot_color: Errors,
    vertex: Errors,
    coverage: Errors,
    uv: Errors,
    part_color: Errors,
    bounds: Errors,
    bounds_presence: usize,
}

/// Returns the largest position error, or infinity when the material differs.
fn compare_part(actual: &Part, expected: &Part, clipped: bool, t: &mut Totals) -> f32 {
    let error = compare_geometry(actual, expected, clipped, t);
    let other_material = actual.page != expected.page || actual.blend != expected.blend;
    let other_tint = actual.dark.is_some() != expected.dark.is_some();
    t.page_or_blend += usize::from(other_material);
    t.dark_presence += usize::from(other_tint);
    if other_material || other_tint {
        f32::INFINITY
    } else {
        error
    }
}

fn compare_geometry(actual: &Part, expected: &Part, clipped: bool, t: &mut Totals) -> f32 {
    t.part_color.push(&actual.color, &expected.color);
    if let (Some(a), Some(e)) = (actual.dark, expected.dark) {
        t.part_color.push(&a, &e);
    }
    // The TypeScript runtime starts a region at its bottom right corner, spine-cpp at the bottom left one.
    let turns = if expected.indices == [0, 1, 2, 2, 3, 0] {
        4
    } else {
        1
    };
    if actual.indices == expected.indices && actual.positions.len() == expected.positions.len() {
        let n = expected.positions.len();
        let distance = |turn: usize| -> f32 {
            (0..n)
                .map(|i| {
                    let (a, e) = (actual.positions[(i + turn) % n], expected.positions[i]);
                    let (ua, ue) = (actual.uvs[(i + turn) % n], expected.uvs[i]);
                    (a[0] - e[0])
                        .abs()
                        .max((a[1] - e[1]).abs())
                        .max((ua[0] - ue[0]).abs())
                        .max((ua[1] - ue[1]).abs())
                })
                .fold(0.0, |m, e| if e >= m || e.is_nan() { e } else { m })
        };
        let turn = (0..turns)
            .min_by(|&l, &r| distance(l).total_cmp(&distance(r)))
            .unwrap_or(0);
        if !clipped || distance(turn) <= POSITION_LIMIT {
            t.parts_reindexed += usize::from(turn != 0);
            let mut worst = 0.0f32;
            for i in 0..n {
                worst = worst.max(
                    t.vertex
                        .push(&actual.positions[(i + turn) % n], &expected.positions[i]),
                );
                t.uv.push(&actual.uvs[(i + turn) % n], &expected.uvs[i]);
            }
            return worst;
        }
    }
    // Clipping a quad split along its other diagonal yields other triangles over the same area.
    t.parts_topology += 1;
    let (a, e) = (Coverage::of(actual), Coverage::of(expected));
    let scale = e.area.sqrt().max(1.0);
    let error = t.coverage.push(
        &[a.center[0], a.center[1], (a.area - e.area) / scale],
        &[e.center[0], e.center[1], 0.0],
    );
    t.uv.push(&a.uv, &e.uv);
    error
}

/// Area and area-weighted means of a triangle list, which do not depend on how it was triangulated.
struct Coverage {
    area: f32,
    center: [f32; 2],
    uv: [f32; 2],
}

impl Coverage {
    fn of(part: &Part) -> Self {
        let mut sums = [0.0f64; 5];
        for triangle in part.indices.as_chunks::<3>().0 {
            let p = triangle.map(|i| part.positions[i as usize].map(f64::from));
            let uv = triangle.map(|i| part.uvs[i as usize].map(f64::from));
            let area = ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]))
                .abs()
                / 2.0;
            sums[0] += area;
            for (sum, corner) in [(1, p), (3, uv)] {
                for axis in 0..2 {
                    sums[sum + axis] +=
                        area * (corner[0][axis] + corner[1][axis] + corner[2][axis]) / 3.0;
                }
            }
        }
        let mean = |i: usize| (sums[i] / sums[0].max(f64::MIN_POSITIVE)) as f32;
        Self {
            area: sums[0] as f32,
            center: [mean(1), mean(2)],
            uv: [mean(3), mean(4)],
        }
    }
}

/// Returns the largest position error, or infinity when the structure differs.
fn compare_frame(
    judge_names: bool,
    actual: &Frame,
    expected: &Frame,
    clipped: bool,
    t: &mut Totals,
) -> f32 {
    let mut worst = 0.0f32;
    let mut structural = false;
    t.frames += 1;

    if actual
        .bones
        .iter()
        .map(Option::is_some)
        .ne(expected.bones.iter().map(Option::is_some))
    {
        t.active_bones += 1;
        structural = true;
    }
    for (a, e) in actual.bones.iter().zip(&expected.bones) {
        if let (Some(a), Some(e)) = (a, e) {
            worst = worst.max(t.bone_position.push(&a[4..], &e[4..]));
            t.bone_matrix.push(&a[..4], &e[..4]);
        }
    }
    if actual.draw_order != expected.draw_order {
        t.draw_order += 1;
        structural = true;
    }
    let names_differ = judge_names
        && actual
            .slots
            .iter()
            .zip(&expected.slots)
            .any(|(a, e)| a.attachment != e.attachment);
    if names_differ {
        t.attachments += 1;
        structural = true;
    }
    // -1 stands for the setup frame, which some crates store as 0.
    if actual
        .slots
        .iter()
        .zip(&expected.slots)
        .any(|(a, e)| a.sequence.max(0) != e.sequence.max(0))
    {
        t.sequences += 1;
    }
    for (a, e) in actual.slots.iter().zip(&expected.slots) {
        t.slot_color.push(&a.color, &e.color);
        if let (Some(a), Some(e)) = (a.dark, e.dark) {
            t.slot_color.push(&a, &e);
        }
    }

    let same_slots = actual.parts.len() == expected.parts.len()
        && actual
            .parts
            .iter()
            .zip(&expected.parts)
            .all(|(a, e)| a.slot.is_none() || a.slot == e.slot);
    if same_slots {
        for (a, e) in actual.parts.iter().zip(&expected.parts) {
            t.parts += 1;
            worst = worst.max(compare_part(a, e, clipped, t));
        }
    } else {
        t.part_list += 1;
        structural = true;
    }

    if let (Some(a), Some(e)) = (&actual.boxes, &expected.boxes) {
        t.boxes_seen += e.len();
        let close = a.len() == e.len()
            && a.iter()
                .flatten()
                .zip(e.iter().flatten())
                .all(|(a, e)| (a[0] - e[0]).abs().max((a[1] - e[1]).abs()) < POSITION_LIMIT);
        if !close {
            t.boxes += 1;
        }
    }
    match (&actual.bounds, &expected.bounds) {
        (Some(a), Some(e)) => drop(t.bounds.push(a, e)),
        (None, None) => {}
        _ => t.bounds_presence += 1,
    }
    if structural { f32::INFINITY } else { worst }
}

fn same_event(a: &LoggedEvent, e: &LoggedEvent, keyed_only: bool) -> bool {
    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    a.step == e.step
        && a.kind == e.kind
        && (keyed_only || (a.track == e.track && a.animation == e.animation))
        && a.name == e.name
        && a.int == e.int
        && a.string == e.string
        && close(a.time, e.time)
        && close(a.float, e.float)
        // The reference leaves volume at 0 for events without audio, where it means nothing.
        && (e.volume == 0.0 || (close(a.volume, e.volume) && close(a.balance, e.balance)))
}

fn same_events(actual: &[LoggedEvent], expected: &[LoggedEvent], keyed_only: bool) -> bool {
    let mut expected = expected.iter().filter(|e| !keyed_only || e.kind == "event");
    actual.iter().all(|a| {
        expected
            .next()
            .is_some_and(|e| same_event(a, e, keyed_only))
    }) && expected.next().is_none()
}

fn explain(name: &str, actual: &Frame, expected: &Frame) {
    println!("-- {name} step {}", expected.step);
    let differs =
        |a: &[f32], e: &[f32], limit: f32| a.iter().zip(e).any(|(a, e)| (a - e).abs() > limit);
    for (i, (a, e)) in actual.bones.iter().zip(&expected.bones).enumerate() {
        match (a, e) {
            (Some(a), Some(e))
                if differs(&a[4..], &e[4..], POSITION_LIMIT) || differs(&a[..4], &e[..4], 1e-3) =>
            {
                println!("bone {i}: {a:?} expected {e:?}");
            }
            _ => {}
        }
    }
    if actual.draw_order != expected.draw_order {
        println!(
            "draw order: {:?} expected {:?}",
            actual.draw_order, expected.draw_order
        );
    }
    for (i, (a, e)) in actual.slots.iter().zip(&expected.slots).enumerate() {
        if a.attachment != e.attachment
            || a.sequence.max(0) != e.sequence.max(0)
            || differs(&a.color, &e.color, COLOR_LIMIT)
        {
            println!("slot {i}: {a:?} expected {e:?}");
        }
    }
    println!(
        "drawn: {} expected {}",
        actual.parts.len(),
        expected.parts.len()
    );
    for (i, (a, e)) in actual.parts.iter().zip(&expected.parts).enumerate() {
        let mut t = Totals::default();
        let error = compare_part(a, e, true, &mut t);
        if error > POSITION_LIMIT
            || t.uv.max_since(0) > UV_LIMIT
            || a.slot.is_some() && a.slot != e.slot
        {
            let head = |part: &Part| {
                format!(
                    "{:?} uv {:?}",
                    &part.positions[..part.positions.len().min(4)],
                    &part.uvs[..part.uvs.len().min(4)]
                )
            };
            println!(
                "part {i} slot {:?}: {error}, starts {} expected {}",
                e.slot,
                head(a),
                head(e)
            );
        }
    }
}

struct Run {
    scenario: String,
    color: f32,
    uv: f32,
    group: String,
    worst: f32,
    first_bad_step: Option<u32>,
    note: String,
}

fn play<C: Candidate>(
    data: &C::Data,
    s: &Scenario,
    reference: &Reference,
    clipped: bool,
    y_down: YDown,
    t: &mut Totals,
) -> Result<(f32, Option<u32>, String), String> {
    // chine only knows the placeholder name, even when the skin holds nothing for it, so it is judged by what it draws.
    let judge_names = !C::NAME.starts_with("chine") && !reference.from_cpp();
    let mut candidate = C::start(data, s, y_down)?;
    let mut events = Vec::new();
    let mut worst = 0.0f32;
    let mut first_bad = None;
    let mut expected = reference.frames(s).into_iter().peekable();
    for step in 0..=s.samples.iter().copied().max().unwrap_or(0) {
        for op in s.ops.iter().filter(|op| op.step == step) {
            candidate.command(op)?;
        }
        candidate.step(if step == 0 { 0.0 } else { reference.dt }, s.movement);
        candidate.events(step, &mut events);
        if let Some(frame) = expected.next_if(|f| f.step == step) {
            let actual = candidate.frame();
            if !reference.from_cpp()
                && EXPLAIN
                    .get()
                    .is_some_and(|name| *name == format!("{} [{}] {}", s.rig, s.group, s.label))
            {
                explain(C::NAME, &actual, &frame);
            }
            let error = compare_frame(judge_names, &actual, &frame, clipped, t);
            if error > POSITION_LIMIT && first_bad.is_none() {
                first_bad = Some(step);
            }
            worst = worst.max(error);
        }
    }
    let mut note = String::new();
    if !s.events.is_empty() && !reference.from_cpp() {
        t.event_scenarios += 1;
        if !same_events(&events, &s.events, C::NAME.starts_with("chine")) {
            t.events += 1;
            let keyed_only = C::NAME.starts_with("chine");
            let expected: Vec<_> = s
                .events
                .iter()
                .filter(|e| !keyed_only || e.kind == "event")
                .collect();
            let at = (0..events.len().max(expected.len()))
                .find(|&i| !matches!((events.get(i), expected.get(i)), (Some(a), Some(e)) if same_event(a, e, keyed_only)));
            note = at.map_or(String::new(), |i| {
                format!(
                    "event {i}: got {:?}, expected {:?}",
                    events.get(i),
                    expected.get(i)
                )
            });
        }
    }
    Ok((worst, first_bad, note))
}

/// Measures how far the two official runtimes are apart, which bounds what a candidate can be blamed for.
fn official_spread(ts: &Reference, cpp: &Reference, show: usize) {
    let mut totals = Totals::default();
    let mut runs = Vec::new();
    let clipping = clipping_rigs(ts);
    for (s, c) in ts.scenarios.iter().zip(&cpp.scenarios) {
        let (colors, uvs) = (totals.slot_color.0.len(), totals.uv.0.len());
        let mut worst = 0.0f32;
        let mut first_bad_step = None;
        for (actual, expected) in ts.frames(s).iter().zip(cpp.frames(c)) {
            let clipped = clipping.contains(&s.rig);
            let error = compare_frame(false, actual, &expected, clipped, &mut totals);
            if error > POSITION_LIMIT && first_bad_step.is_none() {
                first_bad_step = Some(expected.step);
            }
            worst = worst.max(error);
        }
        let (color, uv) = (
            totals.slot_color.max_since(colors),
            totals.uv.max_since(uvs),
        );
        totals.wrong_color += usize::from(color > COLOR_LIMIT);
        totals.wrong_uv += usize::from(uv > UV_LIMIT);
        totals.failed += usize::from(worst > POSITION_LIMIT);
        let scenario = format!("{} [{}] {}", s.rig, s.group, s.label);
        runs.push(Run {
            scenario,
            group: s.group.clone(),
            worst,
            color,
            uv,
            first_bad_step,
            note: String::new(),
        });
    }
    totals.scenarios = runs.len();
    println!("\n## spine-core (f64) against spine-cpp (f32)\n");
    report(&mut totals, &mut runs, show);
}

fn clipping_rigs(reference: &Reference) -> BTreeSet<&String> {
    let rigs = reference.rigs.iter().filter(|r| r.clipping);
    rigs.map(|r| &r.id).collect()
}

fn evaluate<C: Candidate>(reference: &Reference, y_down: YDown, only_y_down: bool, show: usize) {
    let mut totals = Totals::default();
    let mut runs = Vec::new();
    let mut loaded = BTreeMap::new();
    let mut load_errors = Vec::new();
    let clipping = clipping_rigs(reference);
    for rig in &reference.rigs {
        let atlas =
            String::from_utf8(reference.read(&rig.atlas).expect("atlas")).expect("utf-8 atlas");
        let bytes = reference.read(&rig.id).expect("skeleton");
        match catch_unwind(|| C::load(&atlas, &bytes, rig.format == "skel")) {
            Ok(Ok(data)) => drop(loaded.insert(rig.id.clone(), data)),
            Ok(Err(error)) => load_errors.push(format!("{}: {error}", rig.id)),
            Err(_) => load_errors.push(format!("{}: PANIC", rig.id)),
        }
    }
    for s in reference
        .scenarios
        .iter()
        .filter(|s| !only_y_down || s.y_down)
    {
        let Some(data) = loaded.get(&s.rig) else {
            continue;
        };
        let name = format!("{} [{}] {}", s.rig, s.group, s.label);
        totals.scenarios += 1;
        let (colors, uvs) = (totals.slot_color.0.len(), totals.uv.0.len());
        match catch_unwind(AssertUnwindSafe(|| {
            play::<C>(
                data,
                s,
                reference,
                clipping.contains(&s.rig),
                y_down,
                &mut totals,
            )
        })) {
            Ok(Ok((worst, first_bad_step, note))) => {
                if worst > POSITION_LIMIT {
                    totals.failed += 1;
                }
                let color = totals.slot_color.max_since(colors);
                let uv = totals.uv.max_since(uvs);
                totals.wrong_color += usize::from(color > COLOR_LIMIT);
                totals.wrong_uv += usize::from(uv > UV_LIMIT);
                runs.push(Run {
                    scenario: name,
                    color,
                    uv,
                    group: s.group.clone(),
                    worst,
                    first_bad_step,
                    note,
                });
            }
            Ok(Err(reason)) => *totals.unsupported.entry(reason).or_default() += 1,
            Err(_) => totals.panics.push(name),
        }
    }

    println!(
        "\n## {} against {} ({y_down:?} y-down{})\n",
        C::NAME,
        if reference.from_cpp() {
            "spine-cpp"
        } else {
            "spine-core"
        },
        if only_y_down {
            ", y-down scenarios only"
        } else {
            ""
        }
    );
    println!("rigs loaded: {}/{}", loaded.len(), reference.rigs.len());
    for error in &load_errors {
        println!("  load failure: {error}");
    }
    report(&mut totals, &mut runs, show);
}

fn report(totals: &mut Totals, runs: &mut [Run], show: usize) {
    println!(
        "scenarios: {}, unsupported: {:?}, panicked: {}",
        totals.scenarios,
        totals.unsupported,
        totals.panics.len()
    );
    for name in totals.panics.iter().take(show) {
        println!("  panic: {name}");
    }
    println!(
        "scenarios over {POSITION_LIMIT} units or with a structural difference: {}/{}",
        totals.failed,
        runs.len()
    );
    println!(
        "scenarios with a slot color error over 1/255: {}/{}",
        totals.wrong_color,
        runs.len()
    );
    println!(
        "scenarios with a uv error over a tenth of a texel: {}/{}",
        totals.wrong_uv,
        runs.len()
    );
    println!(
        "event logs that differ: {}/{}",
        totals.events, totals.event_scenarios
    );
    println!(
        "\n| frames with a difference in | count of {} |\n|---|---|",
        totals.frames
    );
    for (label, count) in [
        ("active bones", totals.active_bones),
        ("draw order", totals.draw_order),
        ("attachments", totals.attachments),
        ("sequence frames", totals.sequences),
        ("list of drawn slots", totals.part_list),
        ("bounding box polygons", totals.boxes),
        ("presence of bounds", totals.bounds_presence),
    ] {
        println!("| {label} | {count} |");
    }
    println!(
        "\nparts compared: {}, through another vertex order: {}, compared by area because clipping triangulated them differently: {}, wrong page or blend: {}, dark tint presence differs: {}, bounding boxes: {}",
        totals.parts,
        totals.parts_reindexed,
        totals.parts_topology,
        totals.page_or_blend,
        totals.dark_presence,
        totals.boxes_seen
    );
    println!("\n| absolute error | samples | mean | p99.9 | max |\n|---|---|---|---|---|");
    for (label, errors) in [
        ("bone world position", &mut totals.bone_position),
        ("bone world matrix", &mut totals.bone_matrix),
        ("slot color, 0..1", &mut totals.slot_color),
        ("vertex position", &mut totals.vertex),
        ("clipped area and centroid", &mut totals.coverage),
        ("uv", &mut totals.uv),
        ("part color, 0..1", &mut totals.part_color),
        ("bounds", &mut totals.bounds),
    ] {
        println!("| {label} | {} |", errors.row());
    }

    let mut groups: BTreeMap<&str, (usize, usize, f32)> = BTreeMap::new();
    for run in runs.iter() {
        let g = groups.entry(&run.group).or_default();
        g.0 += 1;
        g.1 += usize::from(run.worst > POSITION_LIMIT);
        g.2 = g.2.max(if run.worst.is_finite() {
            run.worst
        } else {
            0.0
        });
    }
    println!("\n| group | scenarios | failed | max finite error |\n|---|---|---|---|");
    for (group, (count, failed, worst)) in groups {
        println!("| {group} | {count} | {failed} | {worst:.2e} |");
    }
    runs.sort_by(|a, b| b.worst.total_cmp(&a.worst));
    println!("\nworst colors:");
    let mut by_color: Vec<&Run> = runs.iter().filter(|r| r.color > COLOR_LIMIT).collect();
    by_color.sort_by(|a, b| b.color.total_cmp(&a.color));
    for run in by_color.iter().take(show) {
        println!("  {} {:.3}", run.scenario, run.color);
    }
    println!("worst uvs:");
    let mut by_uv: Vec<&Run> = runs.iter().filter(|r| r.uv > UV_LIMIT).collect();
    by_uv.sort_by(|a, b| b.uv.total_cmp(&a.uv));
    for run in by_uv.iter().take(show) {
        println!("  {} {:.3}", run.scenario, run.uv);
    }
    println!("worst positions:");
    for run in runs.iter().filter(|r| r.worst > POSITION_LIMIT).take(show) {
        println!(
            "  {} {:.3} first bad step {:?}",
            run.scenario, run.worst, run.first_bad_step
        );
    }
    println!("event differences:");
    for run in runs.iter().filter(|r| !r.note.is_empty()).take(show) {
        println!("  {}: {}", run.scenario, run.note);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, examples, rest @ ..] = args.as_slice() else {
        eprintln!("usage: compare <reference dir> <examples dir> [--worst N]");
        std::process::exit(2);
    };
    let show = rest
        .iter()
        .skip_while(|a| *a != "--worst")
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(10);
    let reference = Reference::open(Path::new(root), Path::new(examples))
        .expect("reference data; run reference/generate.mjs first");
    if let Some(name) = rest.iter().skip_while(|a| *a != "--explain").nth(1) {
        let _ = EXPLAIN.set(name.clone());
    }
    println!(
        "reference: spine-core {}, {} scenarios",
        reference.spine_core,
        reference.scenarios.len()
    );
    std::panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
    let cpp = Reference::open_cpp(Path::new(root), Path::new(examples)).expect("cpp-frames.bin");
    if let Some(cpp) = &cpp {
        official_spread(&reference, cpp, show);
        evaluate::<Spine2d>(cpp, YDown::Native, false, show);
        evaluate::<SpineRuntime>(cpp, YDown::Native, false, show);
        evaluate::<Chine>(cpp, YDown::Native, false, show);
    }
    evaluate::<Spine2d>(&reference, YDown::Native, false, show);
    evaluate::<Spine2d>(&reference, YDown::Mirror, true, show);
    evaluate::<SpineRuntime>(&reference, YDown::Native, false, show);
    evaluate::<SpineRuntime>(&reference, YDown::Mirror, true, show);
    evaluate::<Chine>(&reference, YDown::Native, false, show);
    evaluate::<Chine>(&reference, YDown::Mirror, true, show);
}
