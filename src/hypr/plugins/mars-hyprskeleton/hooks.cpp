// Function hooks: the replacement functions, which hooks are on, and when they switch on and off.
#include "hooks.hpp"
#include "cards.hpp"
#include "draw.hpp"
#include "focus.hpp"
#include "reserve.hpp"

namespace mars_hyprskeleton {

using UpdateTiledAlgoFn = void (*)(Layout::CAlgorithm*, UP<Layout::ITiledAlgorithm>&&);
using RenderWindowsFn   = void (*)(Render::IHyprRenderer*, Render::CRenderContext&, PHLMONITOR, PHLWORKSPACE, const Time::steady_tp&, Render::eSceneMode);
using CommitWindowFn    = void (*)(Desktop::View::CWindow*, bool);
using PredictSizeFn     = std::optional<Vector2D> (*)(Layout::CLayoutManager*);
using SetGradientFn     = void (*)(CAnimatedDecorationGradient*, const Config::CGradientValueData&, bool);
using BorderDrawFn      = void (*)(CHyprBorderDecoration*, Render::CRenderContext&, PHLMONITOR, float const&, const Render::SWindowRenderPresentation&);
using CloseWindowFn     = Config::Actions::ActionResult (*)(std::optional<PHLWINDOW>);
using ReadRulesFn       = bool (*)(Desktop::Rule::CWindowRuleApplicator*, bool);
using RenderFadeoutsFn  = void (*)(Render::IHyprRenderer*, Render::CRenderContext&, PHLMONITOR, Desktop::eFadeoutPlane, PHLWORKSPACE, Render::eSceneMode);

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

SP<SCard> cardHoldingFocus() {
    const auto CARD = g_hold.card.lock();
    if (!CARD || !g_hold.takenAt || CARD->claimed || CARD->leaveAt || Desktop::focusState()->window())
        return nullptr;
    if (const auto WS = CARD->workspace.lock(); !WS || !WS->visible())
        return nullptr;
    return CARD;
}

Config::Actions::ActionResult onCloseWindow(std::optional<PHLWINDOW> window) {
    if (const auto CARD = window ? nullptr : cardHoldingFocus(); CARD && find(CARD->token)) {
        const auto TOKEN = CARD->token;
        drop(TOKEN, true);
        post("cancelled," + TOKEN);
        return {};
    }
    return reinterpret_cast<CloseWindowFn>(g_closeWindowHook->m_original)(std::move(window));
}

void onCommitWindow(Desktop::View::CWindow* self, bool initial) {
    const auto PREV = g_committing;
    if (initial)
        g_committing = self;
    reinterpret_cast<CommitWindowFn>(g_commitWindowHook->m_original)(self, initial);
    g_committing = PREV;
}

bool onReadStaticRules(Desktop::Rule::CWindowRuleApplicator* self, bool preRead) {
    const bool RECHECK = reinterpret_cast<ReadRulesFn>(g_readRulesHook->m_original)(self, preRead);
    if (!preRead)
        sendHome(self);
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

void onRenderWindows(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, PHLWORKSPACE ws, const Time::steady_tp& time, Render::eSceneMode mode) {
    if (mon && ws && !g_cards.empty())
        drawCards(ctx, mon, ws, mode, false);
    reinterpret_cast<RenderWindowsFn>(g_renderWindowsHook->m_original)(self, ctx, mon, ws, time, mode);
    if (mon && ws && !g_cards.empty())
        drawHandoffBorders(ctx, mon, ws, mode);
}

void onRenderFadeouts(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLMONITOR mon, Desktop::eFadeoutPlane plane, PHLWORKSPACE ws, Render::eSceneMode mode) {
    reinterpret_cast<RenderFadeoutsFn>(g_renderFadeoutsHook->m_original)(self, ctx, mon, plane, ws, mode);
    if (plane != Desktop::FADEOUT_PLANE_WINDOW_TILED || !mon || !ws || g_cards.empty())
        return;
    refreshFloating();
    drawCards(ctx, mon, ws, mode, true);
}

void setHook(CFunctionHook* hook, bool on) {
    if (!hook || g_hooked[hook] == on)
        return;
    g_hooked[hook] = on ? hook->hook() : !hook->unhook();
}

bool hooked(CFunctionHook* hook) {
    return hook && g_hooked[hook];
}

void setCloseHook(bool on) {
    setHook(g_closeWindowHook, on);
}

void setHooks(bool cards, bool claims) {
    if (cards) {
        setHook(g_renderWindowsHook, true);
        setHook(g_renderFadeoutsHook, true);
    }
    if (claims) {
        setHook(g_commitWindowHook, true);
        setHook(g_predictSizeHook, true);
        setHook(g_readRulesHook, true);
        setHook(g_scrollingNewTargetHook, true);
    }
    if (cards && claims)
        return;
    g_tidy = g_pEventLoopManager->doLaterLock([] {
        if (g_cards.empty()) {
            setHook(g_renderWindowsHook, false);
            setHook(g_renderFadeoutsHook, false);
        }
        if (!handingOff())
            setHook(g_borderDrawHook, false);
        if (!placedAny()) {
            setHook(g_commitWindowHook, false);
            setHook(g_predictSizeHook, false);
            setHook(g_readRulesHook, false);
            setHook(g_scrollingNewTargetHook, false);
        }
    });
}

}
