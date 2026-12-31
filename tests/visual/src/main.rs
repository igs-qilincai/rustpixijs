//! Command line of the harness. `tests/visual/run.mjs` drives it together with the browser.

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    _ = console_log::init_with_level(log::Level::Warn);
}

/// Exported from here because the linker drops exports of a library that nothing in the binary uses.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = captureScene)]
pub async fn capture_scene(
    suite: String,
    id: String,
    control: bool,
    backend: String,
    fault: Option<String>,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsError> {
    rpixi_visual::web::capture_scene(suite, id, control, backend, fault).await
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    env_logger::init();
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::BTreeMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use rpixi_visual::engine::Backend;
    use rpixi_visual::fault::{Fault, inject};
    use rpixi_visual::judge::{self, CaptureStore, Selection};
    use rpixi_visual::manifest::Baseline;
    use rpixi_visual::output;
    use rpixi_visual::paths::Paths;
    use rpixi_visual::runner::{Record, Suite, Variant, capture};
    use rpixi_visual::scene::Assets;
    use rpixi_visual::upstream::{Handling, TestManifest, Upstream, verify};

    const USAGE: &str = "\
usage: visual <command> [options]

  clear     empty the output directory
  capture   draw the scenes on Metal and store the pictures
  jobs      print the pictures a backend has to produce, as JSON
  judge     compare the stored pictures with their references and write the report
  bless     store the Metal picture of a scene as its own reference
  check     compare scenes.toml and upstream-tests.toml with the upstream checkout

options:
  --suite <M0..M9|selftest>   what to run
  --backend <name>            metal, webgpu or webgl2; repeat to select several
  --scene <id>                repeat to select several
  --out <directory>           where captures and the report are stored
  --fault <name>              defect to show, for the self-test
  --timeout <seconds>         per scene, default 30
  --continue                  keep the pictures of an interrupted capture and draw the rest
  --replace                   let bless overwrite a picture";

    /// Exit code for problems that kept the run from giving a verdict.
    const NO_VERDICT: u8 = 2;
    /// Exit code of `capture` after a scene that never finished. The caller continues without it.
    const INTERRUPTED: i32 = 3;

    struct Options {
        selection: Selection,
        out: PathBuf,
        fault: Option<Fault>,
        replace: bool,
        resume: bool,
        timeout: Duration,
    }

    pub fn main() -> ExitCode {
        let mut arguments = std::env::args().skip(1);
        let result = match arguments.next().as_deref() {
            Some("check") => check(),
            Some(command @ ("clear" | "capture" | "jobs" | "judge" | "bless")) => parse(arguments)
                .and_then(|options| match command {
                    "clear" => clear(&options),
                    "capture" => capture_all(&options),
                    "jobs" => print_jobs(&options),
                    "judge" => judge_all(&options),
                    _ => bless(&options),
                }),
            _ => Err(USAGE.to_owned()),
        };
        result.unwrap_or_else(|message| {
            eprintln!("{message}");
            ExitCode::from(NO_VERDICT)
        })
    }

    fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
        let mut suite = None;
        let mut out = None;
        let mut backends = Vec::new();
        let mut scenes = Vec::new();
        let mut fault = None;
        let mut replace = false;
        let mut resume = false;
        let mut timeout = Duration::from_secs(30);
        while let Some(name) = arguments.next() {
            if name == "--replace" || name == "--continue" {
                replace |= name == "--replace";
                resume |= name == "--continue";
                continue;
            }
            let Some(value) = arguments.next() else {
                return Err(format!("{name} needs a value\n\n{USAGE}"));
            };
            let unknown = || format!("unknown value for {name}: {value}");
            match name.as_str() {
                "--suite" => suite = Some(Suite::from_name(&value).ok_or_else(unknown)?),
                "--backend" => backends.push(Backend::from_name(&value).ok_or_else(unknown)?),
                "--scene" => scenes.push(value),
                "--out" => out = Some(PathBuf::from(value)),
                "--fault" => fault = Some(Fault::from_name(&value).ok_or_else(unknown)?),
                "--timeout" => {
                    let seconds = value.parse().map_err(|_| unknown())?;
                    timeout = Duration::try_from_secs_f64(seconds).map_err(|_| unknown())?;
                }
                _ => return Err(format!("unknown option {name}\n\n{USAGE}")),
            }
        }
        Ok(Options {
            selection: Selection {
                suite: suite.ok_or("--suite is missing")?,
                backends,
                scenes,
            },
            out: out.ok_or("--out is missing")?,
            fault,
            replace,
            resume,
            timeout,
        })
    }

    fn clear(options: &Options) -> Result<ExitCode, String> {
        output::clear(&options.out).map_err(|error| error.to_string())?;
        Ok(ExitCode::SUCCESS)
    }

    /// The files of this repository and of an upstream checkout that is known to be unchanged.
    fn verified_paths() -> Result<Paths, String> {
        let paths = Paths::from_env();
        verify(&paths).map_err(|error| error.to_string())?;
        Ok(paths)
    }

    fn capture_all(options: &Options) -> Result<ExitCode, String> {
        const BACKEND: Backend = Backend::Metal;
        let paths = verified_paths()?;
        output::claim(&options.out).map_err(|error| error.to_string())?;
        let suite = options.selection.suite;
        let store = CaptureStore::new(&options.out);
        let text = |error: judge::JudgeError| error.to_string();
        if !options.resume {
            store.clear(BACKEND).map_err(text)?;
        }
        inject(options.fault);
        let watchdog = Watchdog::start(store.clone(), BACKEND, options.timeout);
        for (id, variant) in judge::jobs(&paths, &options.selection, BACKEND).map_err(text)? {
            if options.resume && store.contains(BACKEND, &id, variant) {
                continue;
            }
            watchdog.watch(Some((Instant::now(), id.clone(), variant)));
            let drawing = capture(suite, &id, variant, BACKEND, Assets::new(paths.upstream()));
            let result = catch_unwind(AssertUnwindSafe(|| pollster::block_on(drawing)));
            watchdog.watch(None);
            let (record, frame) = match result {
                Ok(None) => continue,
                Ok(Some(Ok((info, frame)))) => (Record::Captured(info), Some(frame)),
                Ok(Some(Err(error))) => (failed(error.to_string()), None),
                Err(panic) => (
                    failed(format!("panicked: {}", panic_message(&*panic))),
                    None,
                ),
            };
            store
                .save(BACKEND, &id, variant, &record, frame.as_ref())
                .map_err(text)?;
        }
        Ok(ExitCode::SUCCESS)
    }

    type Watched = Option<(Instant, String, Variant)>;

    /// Ends the process when a scene takes too long, because a thread that waits for the GPU cannot
    /// be stopped in any other way.
    struct Watchdog(Arc<Mutex<Watched>>);

    impl Watchdog {
        fn start(store: CaptureStore, backend: Backend, timeout: Duration) -> Self {
            let watched = Arc::new(Mutex::new(None));
            let watchdog = Self(Arc::clone(&watched));
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                    let watched = watched.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some((started, id, variant)): &Watched = &watched else {
                        continue;
                    };
                    if started.elapsed() > timeout {
                        let record = failed(format!("no result after {} s", timeout.as_secs_f64()));
                        if let Err(error) = store.save(backend, id, *variant, &record, None) {
                            eprintln!("{error}");
                            std::process::exit(NO_VERDICT.into());
                        }
                        std::process::exit(INTERRUPTED);
                    }
                }
            });
            watchdog
        }

        fn watch(&self, scene: Watched) {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = scene;
        }
    }

    fn failed(message: String) -> Record {
        Record::Failed { message }
    }

    fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
        panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("no message")
    }

    fn print_jobs(options: &Options) -> Result<ExitCode, String> {
        let paths = verified_paths()?;
        let registered = options.selection.suite.registered();
        let mut jobs = BTreeMap::new();
        for backend in Backend::ALL {
            let list: Vec<_> = judge::jobs(&paths, &options.selection, backend)
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|(id, _)| registered.contains(&id.as_str()))
                .map(|(id, variant)| (id, variant == Variant::Control))
                .collect();
            jobs.insert(backend.name(), list);
        }
        let json = serde_json::to_string(&jobs).map_err(|error| error.to_string())?;
        println!("{json}");
        Ok(ExitCode::SUCCESS)
    }

    fn judge_all(options: &Options) -> Result<ExitCode, String> {
        let summary = judge::judge(&Paths::from_env(), &options.selection, &options.out)
            .map_err(|error| error.to_string())?;
        println!("{}", summary.to_markdown());
        Ok(if summary.succeeded() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }

    fn bless(options: &Options) -> Result<ExitCode, String> {
        let selection = &options.selection;
        if selection.scenes.is_empty() {
            return Err("bless needs at least one --scene".to_owned());
        }
        let paths = Paths::from_env();
        for id in &selection.scenes {
            judge::bless(&paths, selection.suite, id, &options.out, options.replace)
                .map_err(|error| error.to_string())?;
            println!("{id}: stored. A reviewer has to look at the picture before it counts.");
            println!("Run `cargo test -p rpixi-visual` to see what could be missing unnoticed.");
        }
        Ok(ExitCode::SUCCESS)
    }

    fn check() -> Result<ExitCode, String> {
        let paths = Paths::from_env();
        let upstream = Upstream::open(&paths).map_err(|error| error.to_string())?;
        let scenes =
            judge::read_manifest(&paths.scene_manifest()).map_err(|error| error.to_string())?;
        let path = paths.test_manifest();
        let tests = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let tests =
            TestManifest::parse(&tests).map_err(|error| format!("{}: {error}", path.display()))?;

        let mut per_milestone = BTreeMap::<_, [usize; 3]>::new();
        for entry in &scenes.scenes {
            let counts = per_milestone.entry(entry.milestone).or_default();
            counts[match entry.baseline {
                Baseline::Upstream => 0,
                Baseline::Own => 1,
                Baseline::Excluded => 2,
            }] += 1;
        }
        println!(
            "{} scenes upstream, listed by milestone:",
            upstream.scenes().len()
        );
        for (milestone, [reference, own, excluded]) in per_milestone {
            println!(
                "  {:4} {reference:3} upstream {own:3} self {excluded:3} excluded",
                milestone.name()
            );
        }
        println!(
            "{} test files upstream, listed by handling:",
            upstream.tests().len()
        );
        for handling in [Handling::Port, Handling::Partial, Handling::NotApplicable] {
            let files = tests.files.iter().filter(|file| file.handling == handling);
            let (count, cases, kept) = files.fold((0, 0, 0), |(count, cases, kept), file| {
                (count + 1, cases + file.cases, kept + file.kept())
            });
            println!(
                "  {count:3} {}: {kept} of {cases} cases are ported",
                handling.name()
            );
        }
        for ((milestone, owner), count) in tests.kept_cases() {
            println!("  {milestone:4} {owner:5} {count:4} cases");
        }

        let mut problems = upstream.check_scenes(&scenes);
        problems.extend(upstream.check_tests(&tests));
        if problems.is_empty() {
            println!("Both lists match upstream.");
            return Ok(ExitCode::SUCCESS);
        }
        eprintln!("{}", problems.join("\n"));
        Ok(ExitCode::FAILURE)
    }
}
