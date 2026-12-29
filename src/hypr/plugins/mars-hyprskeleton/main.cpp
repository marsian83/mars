// Plugin entry: config values, the hooks and the exported PLUGIN_* functions.
#include "common.hpp"
#include "cards.hpp"
#include "focus.hpp"
#include "hand.hpp"
#include <hyprland/src/debug/log/Logger.hpp>
#include "hooks.hpp"
#include "in_use.hpp"
#include "lua.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "scroll.hpp"
#include "waiting.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

namespace mars_hyprskeleton {

void registerConfig() {
    using namespace Config::Values;
    cfg.bg            = makeShared<CColorValue>("plugin:mars_hyprskeleton:bg", "glass tint, the scheme's background", 0xFF2D353B);
    cfg.fg            = makeShared<CColorValue>("plugin:mars_hyprskeleton:fg", "letter and caption, the scheme's foreground", 0xFFD3C6AA);
    cfg.glassAlpha    = makeShared<CFloatValue>("plugin:mars_hyprskeleton:glass_alpha", "tint alpha over the blur", 0.85F, SFloatValueOptions{.min = 0.F, .max = 1.F});
    cfg.font          = makeShared<CStringValue>("plugin:mars_hyprskeleton:font", "caption and letter font", "system-ui");
    for (const auto& v : std::initializer_list<SP<IValue>>{cfg.bg, cfg.fg, cfg.glassAlpha, cfg.font})
        HyprlandAPI::addConfigValueV2(PHANDLE, v);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_hyprskeleton:reduced_motion");
}

CFunctionHook* hookIfThere(const std::string& function, const std::string& wanted, void* ours, const char* without) {
    try {
        return mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", function, wanted, ours);
    } catch (const std::exception& e) {
        Log::logger->log(Log::WARN, std::format("[mars-hyprskeleton] {}: {}", without, e.what()));
        return nullptr;
    }
}

}

using namespace mars_hyprskeleton;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland("mars-hyprskeleton");

    registerConfig();

    g_updateTiledAlgoHook = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "updateTiledAlgo", "Layout::CAlgorithm::updateTiledAlgo(", rc<void*>(&onUpdateTiledAlgo));
    g_renderWindowsHook   = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "renderWorkspaceWindows",
                                                  "Render::IHyprRenderer::renderWorkspaceWindows(Render::CRenderContext&, Hyprutils::Memory::CSharedPointer<Monitor::CMonitor>, "
                                                  "Hyprutils::Memory::CSharedPointer<Workspace::CHLWorkspace>, std::chrono::time_point<std::chrono::_V2::steady_clock, "
                                                  "std::chrono::duration<long, std::ratio<1l, 1000000000l> > > const&, Render::eSceneMode)",
                                                  rc<void*>(&onRenderWindows));
    g_renderCoveredHook   = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "renderWorkspaceWindowsFullscreen",
                                                  "Render::IHyprRenderer::renderWorkspaceWindowsFullscreen(Render::CRenderContext&, Hyprutils::Memory::CSharedPointer<Monitor::CMonitor>, "
                                                  "Hyprutils::Memory::CSharedPointer<Workspace::CHLWorkspace>, std::chrono::time_point<std::chrono::_V2::steady_clock, "
                                                  "std::chrono::duration<long, std::ratio<1l, 1000000000l> > > const&, Render::eSceneMode)",
                                                  rc<void*>(&onRenderCovered));
    g_commitWindowHook    = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "commitWindow", "Desktop::View::CWindow::commitWindow(", rc<void*>(&onCommitWindow));
    g_predictSizeHook     = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "predictSizeForNewTiledTarget", "Layout::CLayoutManager::predictSizeForNewTiledTarget(", rc<void*>(&onPredictSize));
    g_setGradientHook     = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "setTarget", "CAnimatedDecorationGradient::setTarget(", rc<void*>(&onSetGradient));
    g_borderDrawHook      = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "draw", "CHyprBorderDecoration::draw(", rc<void*>(&onBorderDraw));
    g_closeWindowHook     = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "closeWindow", "Config::Actions::closeWindow(", rc<void*>(&onCloseWindow));
    g_readRulesHook       = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "readStaticRules", "Desktop::Rule::CWindowRuleApplicator::readStaticRules(", rc<void*>(&onReadStaticRules));
    g_scrollingNewTargetHook =
        mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "newTarget", "Layout::Tiled::CScrollingAlgorithm::newTarget(", rc<void*>(&onScrollingNewTarget));
    g_windowAtHook = mars_hypr::createHook(PHANDLE, "mars-hyprskeleton", "windowAt", "Desktop::CViewHitTester::windowAt(", rc<void*>(&onWindowAt));
    g_mouseActionHook = hookIfThere("mouse", "Config::Actions::mouse(", rc<void*>(&onMouseAction), "launch cards can't be dragged or resized");
    g_fullscreenWindowHook =
        hookIfThere("fullscreenWindow", "Config::Actions::fullscreenWindow(Fullscreen::eFullscreenMode, bool,", rc<void*>(&onFullscreenWindow), "launch cards don't answer to the maximize and fullscreen keys");
    if (!g_updateTiledAlgoHook->hook())
        throw std::runtime_error("[mars-hyprskeleton] could not hook updateTiledAlgo");
    setHook(g_readRulesHook, true);

    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "reserve", luaReserve);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "claim_next", luaClaimNext);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "set_caption", luaSetCaption);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "release", luaRelease);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "close", luaClose);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "minimize", luaMinimize);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "bring_back", luaBringBack);
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_hyprskeleton", "list", luaList);

    g_openEarlyListener        = Event::bus()->m_events.window.openEarly.listen([](PHLWINDOW w) { onOpenEarly(w); });
    g_workspaceRemovedListener = Event::bus()->m_events.workspace.removed.listen([](PHLWORKSPACEREF) { onWorkspaceRemoved(); });
    watchHands();
    watchArrivals();

    return {"mars-hyprskeleton", "reserves a layout slot for a window that is about to open", "marsian", "0.2"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_openEarlyListener.reset();
    g_workspaceRemovedListener.reset();
    forgetGrip();
    forgetHands();
    forgetArrivals();
    for (auto* hook : {&g_updateTiledAlgoHook, &g_renderWindowsHook, &g_renderCoveredHook, &g_commitWindowHook, &g_predictSizeHook, &g_setGradientHook, &g_borderDrawHook,
                       &g_closeWindowHook, &g_fullscreenWindowHook, &g_readRulesHook, &g_scrollingNewTargetHook, &g_windowAtHook, &g_mouseActionHook})
        if (auto* made = std::exchange(*hook, nullptr))
            HyprlandAPI::removeFunctionHook(PHANDLE, made);
    g_hooked.clear();
    std::vector<std::string> tokens;
    for (const auto& r : g_reservations)
        tokens.push_back(r.token);
    for (const auto& t : tokens)
        drop(t, true);
    for (const auto& c : g_cards) {
        damageCard(*c);
        liftOpenStyle(*c);
    }
    stopHold();
    g_cards.clear();
    g_stageListener.reset();
    g_activeListener.reset();
    g_tidy.reset();
    g_holdTidy.reset();
    g_focusBack.reset();
    g_snapTidy.reset();
    g_lostTidy.reset();
    g_landingCheck.reset();
    forgetPointer();
    forgetSizes();
    for (const auto* fn : {"reserve", "claim_next", "set_caption", "release", "close", "minimize", "bring_back", "list"})
        HyprlandAPI::removeLuaFunction(PHANDLE, "mars_hyprskeleton", fn);
}
