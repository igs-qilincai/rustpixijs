//! Parsers can finish synchronously, discard a dependency future, or load files while unloading.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::assets::{
    Asset, AssetError, Assets, AssetsOptions, LoadContext, LoadOptions, LoaderParser, LocalFuture,
    ResolvedAsset,
};

use super::{BASE, World, async_test};

const PARENT: &str = "parent.sync";
const CHILD: &str = "child.sync";

#[derive(Clone, Copy, Default)]
enum Action {
    #[default]
    Ready,
    Load(&'static str),
    Fail,
    FailAfterLoading,
    Abandon,
    Wait,
    Unload,
}

#[derive(Default)]
struct Scenario {
    parent: Cell<Action>,
    child: Cell<Action>,
    assets: Cell<Option<Assets>>,
    saved: Cell<Option<LoadContext>>,
    unloaded: Cell<usize>,
}

fn request(name: &str) -> ResolvedAsset {
    ResolvedAsset::new(format!("{BASE}{name}"), Default::default())
}

struct Synchronous(Rc<Scenario>);

impl LoaderParser for Synchronous {
    fn id(&self) -> &str {
        "synchronous"
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        url.ends_with(".sync")
    }

    fn load(
        &self,
        url: &str,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let state = self.0.clone();
        let action = if url.ends_with(PARENT) {
            state.parent.get()
        } else {
            state.child.get()
        };
        let ctx = ctx.clone();
        Box::pin(async move {
            match action {
                Action::Ready => {}
                Action::Load(name) => {
                    ctx.load_shared(request(name)).await?;
                }
                Action::Fail => return Err(AssetError::Missing(CHILD.to_owned())),
                Action::FailAfterLoading => {
                    ctx.load_shared(request(CHILD)).await?;
                    state.saved.set(Some(ctx));
                    return Err(AssetError::Missing(PARENT.to_owned()));
                }
                Action::Abandon => {
                    let mut pending = Box::pin(ctx.load_shared(request(CHILD)));
                    std::future::poll_fn(|cx| {
                        assert!(pending.as_mut().poll(cx).is_pending());
                        std::task::Poll::Ready(())
                    })
                    .await;
                    drop(pending);
                }
                Action::Wait => {
                    ctx.fetch(&format!("{BASE}resume")).await?;
                }
                Action::Unload => drop(state.assets.take().unwrap().unload(PARENT)),
            }
            Ok(Asset::custom(()))
        })
    }

    fn unload(
        &self,
        _: Asset,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        let (state, ctx) = (self.0.clone(), ctx.clone());
        Box::pin(async move {
            state.unloaded.set(state.unloaded.get() + 1);
            if matches!(state.parent.get(), Action::FailAfterLoading) {
                // The parent has taken its list of dependencies. Neither its borrowed context nor
                // the cleanup context may pin another file on its behalf.
                let expired = state.saved.take().unwrap();
                let error = expired.load_shared(request("late.sync")).await.unwrap_err();
                assert!(matches!(error, AssetError::Cancelled));
                let error = ctx.load(request(PARENT)).await.unwrap_err();
                assert!(matches!(error.cause(), AssetError::Cycle(_)));
                let error = ctx.unload(&request(PARENT).src).await.unwrap_err();
                assert!(matches!(error.cause(), AssetError::Cycle(_)));
            }
            Ok(())
        })
    }
}

fn install(world: &World, parent: Action, child: Action) -> Rc<Scenario> {
    let state = Rc::<Scenario>::default();
    state.parent.set(parent);
    state.child.set(child);
    world.assets.add_parser(Synchronous(state.clone()));
    state
}

#[async_test]
async fn an_immediate_cycle_does_not_cache_the_error_as_a_child_result() {
    let mut world = World::ready().await;
    let state = install(&world, Action::Load(CHILD), Action::Load(PARENT));
    let error = world.try_load::<Asset>(PARENT).await.unwrap_err();
    assert!(matches!(error.cause(), AssetError::Cycle(_)));
    state.child.set(Action::Ready);
    world.load::<Asset>(CHILD).await;
}

#[async_test]
async fn synchronous_errors_reach_the_callback_after_the_load_call_returns() {
    let calls = Rc::new(Cell::new(0));
    let events = calls.clone();
    let mut world = World::with(AssetsOptions {
        load_options: LoadOptions::default().with_error(move |_, _| events.set(events.get() + 1)),
        ..Default::default()
    })
    .await;
    install(&world, Action::Load(CHILD), Action::Fail);
    let loading = world.assets.load::<Asset>(PARENT);
    assert_eq!(calls.get(), 0);
    assert!(world.wait(loading).await.is_err());
    assert_eq!(calls.get(), 2);
}

#[async_test]
async fn abandoning_a_pending_request_removes_the_wait_and_the_reservation() {
    let mut world = World::ready().await;
    world.site.add("resume", b"");
    let state = install(&world, Action::Abandon, Action::Wait);
    world.load::<Asset>(PARENT).await;
    world.update();
    assert_eq!(state.unloaded.get(), 1);
    world.unload(PARENT).await;
    state.child.set(Action::Load(PARENT));
    state.parent.set(Action::Wait);
    world.load::<Asset>(CHILD).await;
    world.unload(CHILD).await;
    assert_eq!(state.unloaded.get(), 4);
}

#[async_test]
async fn cleanup_cannot_wait_for_the_parent_that_awaits_it() {
    let mut world = World::ready().await;
    let state = install(&world, Action::FailAfterLoading, Action::Ready);
    let loading = world.assets.load::<Asset>(PARENT);
    world.update();
    assert!(loading.is_finished());
    let error = world.wait(loading).await.unwrap_err();
    assert!(matches!(error.cause(), AssetError::Missing(name) if name == PARENT));
    assert_eq!(state.unloaded.get(), 1);
}

#[async_test]
async fn a_standalone_unload_during_parser_start_is_respected() {
    let mut world = World::ready().await;
    let state = install(&world, Action::Unload, Action::Ready);
    state.assets.set(Some(world.assets.clone()));
    world.load::<Asset>(PARENT).await;
    world.update();
    assert_eq!(state.unloaded.get(), 1);
    assert!(!world.assets.has(PARENT));
}
