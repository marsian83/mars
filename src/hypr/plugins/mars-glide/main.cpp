#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/config/values/types/FloatValue.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/pointer/PointerController.hpp>
#include <hyprland/src/pointer/PointerManager.hpp>
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <optional>
#include <stdexcept>
#include <string>

namespace {

using Clock = std::chrono::steady_clock;

using WarpTo           = void (*)(const Pointer::CPointerController*, const Vector2D&, bool);
using MouseMoveUnified = void (*)(CInputManager*, uint32_t, bool, bool, std::optional<Vector2D>, bool);
using OnMouseMoved     = void (*)(CInputManager*, IPointer::SMotionEvent);
using OnMouseWarp      = void (*)(CInputManager*, IPointer::SMotionAbsoluteEvent);

HANDLE         PHANDLE         = nullptr;
CFunctionHook* g_warpHook      = nullptr;
CFunctionHook* g_unifiedHook   = nullptr;
CFunctionHook* g_movedHook     = nullptr;
CFunctionHook* g_absoluteHook  = nullptr;

SP<Config::Values::CBoolValue>  g_enabled;
SP<Config::Values::CFloatValue> g_duration;

struct SGlide {
    bool              active = false;
    Vector2D          from, to, shown;
    Clock::time_point start;
};

SGlide                g_glide;
SP<CEventLoopTimer>   g_timer;

Clock::duration frameInterval() {
    const auto MON  = Desktop::focusState()->monitor();
    const auto RATE = MON ? std::max(MON->m_refreshRate, 30.F) : 60.F;
    return std::chrono::duration_cast<Clock::duration>(std::chrono::duration<double>(1.0 / RATE));
}

void place(const Vector2D& pos) {
    g_glide.shown = pos;
    Pointer::mgr()->warpTo(pos);
}

void land() {
    if (!g_glide.active)
        return;
    g_glide.active = false;
    g_timer->updateTimeout(std::nullopt);
    place(g_glide.to);
}

void step() {
    if (!g_glide.active)
        return;
    const double MS = std::chrono::duration<double, std::milli>(Clock::now() - g_glide.start).count();
    const double T  = MS / std::max<double>(g_duration->value(), 1.0);
    if (T >= 1.0) {
        land();
        return;
    }
    const double EASED = 1.0 - std::pow(1.0 - T, 3.0);
    place(g_glide.from + (g_glide.to - g_glide.from) * EASED);
    g_timer->updateTimeout(frameInterval());
}

void onWarpTo(const Pointer::CPointerController* self, const Vector2D& pos, bool force) {
    const auto ORIGINAL = reinterpret_cast<WarpTo>(g_warpHook->m_original);

    if (force || mars_hypr::reducedMotion() || !g_enabled->value() || g_duration->value() < 1.F || g_pInputManager->isLocked()) {
        land();
        ORIGINAL(self, pos, force);
        return;
    }

    const Vector2D FROM = g_glide.active ? g_glide.shown : Pointer::mgr()->position();
    g_glide.active      = false;
    ORIGINAL(self, pos, force);
    const Vector2D TO = Pointer::mgr()->position();

    if (FROM.distance(TO) < 4.0)
        return;

    g_glide = {.active = true, .from = FROM, .to = TO, .shown = FROM, .start = Clock::now()};
    place(FROM);
    g_timer->updateTimeout(frameInterval());
}

void onMouseMoveUnified(CInputManager* self, uint32_t time, bool refocus, bool mouse, std::optional<Vector2D> overridePos, bool pointerOnly) {
    const auto ORIGINAL = reinterpret_cast<MouseMoveUnified>(g_unifiedHook->m_original);
    if (!g_glide.active) {
        ORIGINAL(self, time, refocus, mouse, overridePos, pointerOnly);
        return;
    }
    const Vector2D SHOWN = g_glide.shown;
    Pointer::mgr()->warpTo(g_glide.to);
    ORIGINAL(self, time, refocus, mouse, overridePos, pointerOnly);
    if (g_glide.active)
        place(SHOWN);
}

void onMouseMoved(CInputManager* self, IPointer::SMotionEvent e) {
    land();
    reinterpret_cast<OnMouseMoved>(g_movedHook->m_original)(self, e);
}

void onMouseWarp(CInputManager* self, IPointer::SMotionAbsoluteEvent e) {
    land();
    reinterpret_cast<OnMouseWarp>(g_absoluteHook->m_original)(self, e);
}

}

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland("mars-glide");

    using namespace Config::Values;
    g_enabled  = makeShared<CBoolValue>("plugin:mars_glide:enabled", "glide the cursor to where Hyprland warps it", true);
    g_duration = makeShared<CFloatValue>("plugin:mars_glide:duration", "glide length in ms", 90.F, SFloatValueOptions{.min = 0.F, .max = 1000.F});
    HyprlandAPI::addConfigValueV2(PHANDLE, g_enabled);
    HyprlandAPI::addConfigValueV2(PHANDLE, g_duration);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_glide:reduced_motion");

    g_timer = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) { step(); }, nullptr);

    g_warpHook     = mars_hypr::createHook(PHANDLE, "mars-glide", "warpTo", "Pointer::CPointerController::warpTo(", reinterpret_cast<void*>(&onWarpTo));
    g_unifiedHook  = mars_hypr::createHook(PHANDLE, "mars-glide", "mouseMoveUnified", "CInputManager::mouseMoveUnified(", reinterpret_cast<void*>(&onMouseMoveUnified));
    g_movedHook    = mars_hypr::createHook(PHANDLE, "mars-glide", "onMouseMoved", "CInputManager::onMouseMoved(", reinterpret_cast<void*>(&onMouseMoved));
    g_absoluteHook = mars_hypr::createHook(PHANDLE, "mars-glide", "onMouseWarp", "CInputManager::onMouseWarp(", reinterpret_cast<void*>(&onMouseWarp));

    if (!mars_hypr::hookAll(PHANDLE, {g_warpHook, g_unifiedHook, g_movedHook, g_absoluteHook}))
        throw std::runtime_error("[mars-glide] hooking failed");
    // last: a failed init unloads the plugin without PLUGIN_EXIT, and a timer the event loop still
    // holds then has its code unmapped (Hyprland crashes dropping it)
    g_pEventLoopManager->addTimer(g_timer);

    return {"mars-glide", "glides the cursor to where Hyprland warps it", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    land();
    if (g_timer)
        g_pEventLoopManager->removeTimer(g_timer);
    g_timer.reset();
}
