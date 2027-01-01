// Function hooks: the replacement functions, which hooks are on, and when they switch on and off.
#include "hooks.hpp"
#include "cards.hpp"
#include "draw.hpp"
#include "focus.hpp"
#include "hand.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "waiting.hpp"
#include "card_actions.hpp"

namespace mars_hyprskeleton {

using UpdateTiledAlgoFn = void (*)(Layout::CAlgorithm*, UP<Layout::ITiledAlgorithm>&&);
using RenderWindowsFn   = void (*)(Render::IHyprRenderer*, Render::CRenderContext&, PHLMONITOR, PHLWORKSPACE, const Time::steady_tp&, Render::eSceneMode);
using CommitWindowFn    = void (*)(Desktop::View::CWindow*, bool);
using PredictSizeFn     = std::optional<Vector2D> (*)(Layout::CLayoutManager*);
using SetGradientFn     = void (*)(CAnimatedDecorationGradient*, const Config::CGradientValueData&, bool);
using BorderDrawFn      = void (*)(CHyprBorderDecoration*, Render::CRenderContext&, PHLMONITOR, float const&, const Render::SWindowRenderPresentation&);
using CloseWindowFn     = Config::Actions::ActionResult (*)(std::optional<PHLWINDOW>);
using FullscreenWindowFn = Config::Actions::ActionResult (*)(Fullscreen::eFullscreenMode, bool, std::optional<PHLWINDOW>);
using ReadRulesFn       = bool (*)(Desktop::Rule::CWindowRuleApplicator*, bool);

Desktop::View::CWindow* g_committing          = nullptr;

void onUpdateTiledAlgo(Layout::CAlgorithm* self, UP<Layout::ITiledAlgorithm>&& algo) {
    if (!isDwindle(algo.get())) {
        std::vector<std::string> leaving;
        for (const auto& r : g_reservations)
            if (r.target && r.target->space() && r.target->space()->algorithm().get() == self)
                leaving.push_back(r.token);
        for (const auto& t : leaving) {
            if (const auto BACK = endHold(find(t)->card.lock()))
                giveFocusBackLater(BACK);
            drop(t, true);
        }
    }
    reinterpret_cast<UpdateTiledAlgoFn>(g_updateTiledAlgoHook->m_original)(self, std::move(algo));
}

bool ownedBy(const CAnimatedDecorationGradient* gradient, const PHLWINDOW& w) {
    const auto DECO = w ? w->presentation().decoration(DECORATION_BORDER) : nullptr;
    if (!DECO)
        return false;
    const auto* AT    = rc<const char*>(gradient);
    const auto* START = rc<const char*>(DECO.get());
    return AT >= START && AT < START + sizeof(CHyprBorderDecoration);
}

void onSetGradient(CAnimatedDecorationGradient* self, const Config::CGradientValueData& gradient, bool transition) {
    reinterpret_cast<SetGradientFn>(g_setGradientHook->m_original)(self, gradient, transition && !ownedBy(self, g_snapping.lock()));
}

bool cardDrawsBorderOf(const IHyprWindowDecoration* deco) {
    for (const auto& c : g_cards) {
        if (!c->claimed || handoffAlpha(*c) <= 0)
            continue;
        if (const auto W = c->handoff.lock(); W && W->presentation().decoration(DECORATION_BORDER).get() == deco)
            return true;
    }
    return false;
}

void onBorderDraw(CHyprBorderDecoration* self, Render::CRenderContext& ctx, PHLMONITOR mon, float const& a, const Render::SWindowRenderPresentation& presentation) {
    if (cardDrawsBorderOf(self))
        return;
    reinterpret_cast<BorderDrawFn>(g_borderDrawHook->m_original)(self, ctx, mon, a, presentation);
}

Config::Actions::ActionResult onCloseWindow(std::optional<PHLWINDOW> window) {
    if (const auto CARD = window ? nullptr : cardHoldingFocus()) {
        closeCard(CARD);
        return {};
    }
    return reinterpret_cast<CloseWindowFn>(g_closeWindowHook->m_original)(std::move(window));
}

Config::Actions::ActionResult onFullscreenWindow(Fullscreen::eFullscreenMode mode, bool layoutAware, std::optional<PHLWINDOW> window) {
    if (const auto CARD = window ? nullptr : cardHoldingFocus()) {
        toggleFill(CARD, mode);
        return {};
    }
    return reinterpret_cast<FullscreenWindowFn>(g_fullscreenWindowHook->m_original)(mode, layoutAware, std::move(window));
}

void askForCardSize(Desktop::View::CWindow& w) {
    if (w.backend().isX11())
        return;
    SNewWindow facts{.appClass = w.backend().metadata().appID, .pid = w.backend().pid(), .cgroup = std::nullopt};
    for (const auto& r : g_reservations) {
        const auto CARD = r.card.lock();
        if (!r.floating || !CARD || !launchedBy(r, facts))
            continue;
        if (CARD->sizedByHand || opensInPart(*CARD))
            w.backend().configure(CBox{{}, windowSizeFrom(*CARD, w)}, w.m_monitor.lock());
        return;
    }
}

void onCommitWindow(Desktop::View::CWindow* self, bool initial) {
    const auto PREV = g_committing;
    if (initial)
        g_committing = self;
    reinterpret_cast<CommitWindowFn>(g_commitWindowHook->m_original)(self, initial);
    g_committing = PREV;
    if (initial && self->backend().valid())
        askForCardSize(*self);
}

bool onReadStaticRules(Desktop::Rule::CWindowRuleApplicator* self, bool preRead) {
    const bool RECHECK = reinterpret_cast<ReadRulesFn>(g_readRulesHook->m_original)(self, preRead);
    if (!preRead) {
        sendHome(self);
        decideWaiting(self);
    }
    return RECHECK;
}

std::optional<Vector2D> onPredictSize(Layout::CLayoutManager* self) {
    if (g_committing) {
        SNewWindow          facts{.appClass = g_committing->backend().metadata().appID, .pid = g_committing->backend().pid(), .cgroup = std::nullopt};
        const auto          WS   = predictedWorkspace();
        const SReservation* best = nullptr;
        for (const auto& r : g_reservations) {
            if (!r.target || !r.target->workspace() || r.target->box().empty() || !launchedBy(r, facts))
                continue;
            if (!best || r.target->workspace() == WS)
                best = &r;
            if (best->target->workspace() == WS)
                break;
        }
        if (best)
            return best->target->box().size() - Vector2D{2.0 * borderSize(), 2.0 * borderSize()};
    }
    return reinterpret_cast<PredictSizeFn>(g_predictSizeHook->m_original)(self);
}

void renderWithCards(CFunctionHook* hook, Render::IHyprRenderer* self, Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& ws, const Time::steady_tp& time,
                     Render::eSceneMode mode) {
    const auto DRAW_WINDOWS = [&] { reinterpret_cast<RenderWindowsFn>(hook->m_original)(self, ctx, mon, ws, time, mode); };
    if (!mon || !ws || g_cards.empty())
        return DRAW_WINDOWS();
    refreshFloating();
    followHandedOver();
    drawWithCards(ctx, mon, ws, mode, DRAW_WINDOWS);
}

void onRenderWindows(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, PHLWORKSPACE ws, const Time::steady_tp& time, Render::eSceneMode mode) {
    renderWithCards(g_renderWindowsHook, self, ctx, mon, ws, time, mode);
}

void onRenderCovered(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, PHLWORKSPACE ws, const Time::steady_tp& time, Render::eSceneMode mode) {
    renderWithCards(g_renderCoveredHook, self, ctx, mon, ws, time, mode);
}

void setHook(CFunctionHook* hook, bool on) {
    if (!hook || g_hooked[hook] == on)
        return;
    g_hooked[hook] = on ? hook->hook() : !hook->unhook();
}

bool hooked(CFunctionHook* hook) {
    return hook && g_hooked[hook];
}

void setFocusedCardHooks(bool on) {
    setHook(g_closeWindowHook, on);
    setHook(g_fullscreenWindowHook, on);
}

void dropIdleHooks() {
    if (g_cards.empty()) {
        setHook(g_renderWindowsHook, false);
        setHook(g_renderCoveredHook, false);
        setHook(g_mouseActionHook, false);
        leavePointer();
    }
    if (!handingOff())
        setHook(g_borderDrawHook, false);
    if (!placedAny()) {
        setHook(g_commitWindowHook, false);
        setHook(g_predictSizeHook, false);
        setHook(g_scrollingNewTargetHook, false);
    }
}

void setHooks(bool cards, bool claims) {
    if (cards) {
        setHook(g_renderWindowsHook, true);
        setHook(g_renderCoveredHook, true);
        setHook(g_mouseActionHook, true);
        guardPointer();
    }
    if (claims) {
        setHook(g_commitWindowHook, true);
        setHook(g_predictSizeHook, true);
        setHook(g_scrollingNewTargetHook, true);
    }
    if (cards && claims)
        return;
    g_tidy = g_pEventLoopManager->doLaterLock([] { dropIdleHooks(); });
}

}
