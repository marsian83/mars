// mars-fling2snap: let go of a floating window fast and it glides on a spring, parking against a screen edge when thrown past one.
#include "common.hpp"
#include "resize.hpp"
#include "lift.hpp"
#include "park.hpp"
#include "spring.hpp"
#include "track.hpp"
#include "mars_hypr/float_place.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

namespace mars_fling2snap {

    using DragController  = Layout::Supplementary::CDragStateController;
    using DragBegin       = void (*)(DragController*, SP<Layout::ITarget>, eMouseBindMode, std::optional<Layout::eRectCorner>, bool);
    using DragEnd         = bool (*)(DragController*);
    using RecheckWorkArea = void (*)(Layout::CSpace*);
    using MouseMove       = void (*)(DragController*, const Vector2D&);
    using ResizeTarget    = void (*)(Layout::CAlgorithm*, const Vector2D&, SP<Layout::ITarget>, Layout::eRectCorner);

    struct SRelease {
        PHLWINDOW window;
        Vector2D  velocity;
    };

    CFunctionHook*                   g_beginHook = nullptr;
    CFunctionHook*                   g_endHook   = nullptr;
    CFunctionHook*                   g_areaHook  = nullptr;
    CFunctionHook*                   g_moveHook  = nullptr;
    CFunctionHook*                   g_sizeHook  = nullptr;
    bool                             g_installed = false;
    PHLWINDOWREF                     g_held;
    std::vector<CHyprSignalListener> g_windowListeners;
    CHyprSignalListener              g_reloadListener;
    CHyprSignalListener              g_refreshListener;

    bool active() {
        return !g_broken && g_installed && cfg.enabled->value();
    }

    void hold(const PHLWINDOW& w) {
        const auto POINTER = g_pInputManager->getMouseCoordsInternal();
        g_held             = w;
        trackBegin(POINTER);
        liftBegin(w, POINTER);
    }

    void dropHeld() {
        trackStop();
        g_held.reset();
    }

    void letGoQuietly() {
        const auto W = g_held.lock();
        dropHeld();
        if (W)
            liftEnd(W);
    }

    void beforeDragBegin(const SP<Layout::ITarget>& target) {
        letGoQuietly();
        const auto W = target ? target->window() : nullptr;
        if (!W)
            return;
        catchGlide(W);
        unpark(W);
    }

    void afterDragBegin(DragController* self, const SP<Layout::ITarget>& target, eMouseBindMode mode) {
        if (mode != MBIND_MOVE || !target || self->target() != target || self->draggingTiled())
            return;
        if (const auto W = target->window(); W && throwable(W))
            hold(W);
    }

    std::optional<SRelease> takeRelease(DragController* self) {
        const auto W = g_held.lock();
        if (!W) {
            dropHeld();
            return std::nullopt;
        }
        const auto TARGET   = self->target();
        const bool MOVED    = TARGET && TARGET->window() == W && self->mode() == MBIND_MOVE && !self->draggingTiled();
        const auto VELOCITY = trackEnd(Clock::now());
        g_held.reset();
        return SRelease{.window = W, .velocity = MOVED ? VELOCITY : Vector2D{}};
    }

    mars_hypr::SAimParams aimParams() {
        return {
            .throwSpeed = cfg.throwSpeed->value(),
            .carry      = cfg.carry->value(),
            .corner     = cfg.corner->value(),
            .side       = cfg.side->value(),
        };
    }

    void throwWindow(const PHLWINDOW& w, const Vector2D& velocity) {
        const auto AIM = mars_hypr::aim(outerBox(w), {velocity.x, velocity.y}, allowedArea(w), aimParams());
        if (AIM.kind == eAim::DROP)
            return;
        const auto RESTED = glide(w, toLogical(w, AIM.rest), velocity);
        if (RESTED && AIM.kind == eAim::PARK)
            park(w, AIM.spot);
    }

    bool placedInHalf(const PHLWINDOW& w) {
        return w->m_ruleApplicator->m_tagKeeper.isTagged(mars_hypr::float_place::HALF_TAG, true);
    }

    void afterRelease(const SRelease& release) {
        if (Desktop::View::validMapped(release.window))
            liftEnd(release.window);
        else
            liftForget(release.window);
        if (throwable(release.window) && !placedInHalf(release.window))
            throwWindow(release.window, release.velocity);
    }

    void onDragBegin(DragController* self, SP<Layout::ITarget> target, eMouseBindMode mode, std::optional<Layout::eRectCorner> forcedEdge, bool exclusive) {
        const auto ORIGINAL = rc<DragBegin>(g_beginHook->m_original);
        if (active())
            guarded("drag begin", [&target] { beforeDragBegin(target); });
        if (active() && mode == MBIND_RESIZE && (!forcedEdge || *forcedEdge == Layout::CORNER_NONE))
            guarded("drag begin", [&target, &forcedEdge] {
                if (const auto EDGE = edgeUnderPointer(target))
                    forcedEdge = EDGE;
            });
        ORIGINAL(self, target, mode, forcedEdge, exclusive);
        if (active())
            guarded("drag begin", [self, &target, mode] { afterDragBegin(self, target, mode); });
    }

    bool onDragEnd(DragController* self) {
        const auto              ORIGINAL = rc<DragEnd>(g_endHook->m_original);
        std::optional<SRelease> release;
        if (active())
            guarded("drag end", [self, &release] { release = takeRelease(self); });
        const bool RESULT = ORIGINAL(self);
        if (release && active())
            guarded("drag end", [&release] { afterRelease(*release); });
        return RESULT;
    }

    void onRecheckWorkArea(Layout::CSpace* self) {
        const auto ORIGINAL = rc<RecheckWorkArea>(g_areaHook->m_original);
        ORIGINAL(self);
        if (!anyParked() || !active())
            return;
        guarded("work area", [] { scheduleRepark(); });
    }

    bool resizingFloating(DragController* self) {
        const auto MODE = self->mode();
        return (MODE == MBIND_RESIZE || MODE == MBIND_RESIZE_FORCE_RATIO || MODE == MBIND_RESIZE_BLOCK_RATIO) && !self->draggingTiled();
    }

    void onMouseMove(DragController* self, const Vector2D& mousePos) {
        const auto           ORIGINAL = rc<MouseMove>(g_moveHook->m_original);
        std::optional<SRect> before;
        SP<Layout::ITarget>  target;
        if (active() && resizingFloating(self))
            guarded("resize", [self, &before, &target] {
                target = self->target();
                before = boxBeforeResize(target);
            });
        ORIGINAL(self, mousePos);
        if (!before || !active())
            return;
        guarded("resize", [&target, &before] {
            if (const auto BOX = keptInside(target, *before)) {
                target->setPositionGlobal(*BOX);
                target->warpPositionSize();
            }
        });
    }

    void onResizeTarget(Layout::CAlgorithm* self, const Vector2D& delta, SP<Layout::ITarget> target, Layout::eRectCorner corner) {
        const auto           ORIGINAL = rc<ResizeTarget>(g_sizeHook->m_original);
        std::optional<SRect> before;
        if (active())
            guarded("resize", [&target, &before] { before = boxBeforeResize(target); });
        ORIGINAL(self, delta, target, corner);
        if (!before || !active())
            return;
        guarded("resize", [self, &target, &before] {
            if (const auto BOX = keptInside(target, *before))
                self->setTargetGeom(*BOX, target);
        });
    }

    void forgetWindow(const PHLWINDOW& w) {
        if (!w)
            return;
        if (g_held.lock() == w)
            dropHeld();
        unpark(w);
        forgetGlide(w);
        liftForget(w);
    }

    template <typename... Args>
    std::function<void(Args...)> guardedHandler(const char* where, void (*handler)(Args...)) {
        return [where, handler](Args... args) {
            if (!g_broken)
                guarded(where, [&] { handler(args...); });
        };
    }

    void onWindowClosed(const PHLWINDOW& w) {
        forgetWindow(w);
    }

    void onWindowFullscreen(const PHLWINDOW& w) {
        if (w && Fullscreen::controller()->isFullscreen(w))
            forgetWindow(w);
    }

    void onWindowFloating(const PHLWINDOW& w) {
        if (w && !w->isFloating())
            forgetWindow(w);
    }

    void onWindowMoved(const PHLWINDOW& w, const PHLWORKSPACE&) {
        if (!w)
            return;
        unpark(w);
        forgetGlide(w);
    }

    void onWorkspaceMoved(const PHLWORKSPACE& ws, const PHLMONITOR& mon) {
        followWorkspace(ws, mon);
    }

    void listenToWindows() {
        auto& events = Event::bus()->m_events;
        g_windowListeners.push_back(events.window.close.listen(guardedHandler("window close", &onWindowClosed)));
        g_windowListeners.push_back(events.window.fullscreen.listen(guardedHandler("window fullscreen", &onWindowFullscreen)));
        g_windowListeners.push_back(events.window.floating.listen(guardedHandler("window floating", &onWindowFloating)));
        g_windowListeners.push_back(events.window.moveToWorkspace.listen(guardedHandler("window workspace", &onWindowMoved)));
        g_windowListeners.push_back(events.workspace.moveToMonitor.listen(guardedHandler("workspace monitor", &onWorkspaceMoved)));
    }

    bool hookDragsAndArea() {
        if (!g_beginHook || !g_endHook || !g_areaHook || !g_moveHook || !g_sizeHook)
            return false;
        if (mars_hypr::hookAll(PHANDLE, {g_beginHook, g_endHook, g_areaHook, g_moveHook, g_sizeHook}))
            return true;
        g_beginHook = g_endHook = g_areaHook = g_moveHook = g_sizeHook = nullptr;
        return false;
    }

    void unhookDragsAndArea() {
        for (auto* hook : {g_beginHook, g_endHook, g_areaHook, g_moveHook, g_sizeHook}) {
            if (hook)
                hook->unhook();
        }
    }

    bool install() {
        if (!hookDragsAndArea())
            return false;
        listenToWindows();
        g_installed = true;
        return true;
    }

    void uninstall() {
        g_installed = false;
        unhookDragsAndArea();
        g_windowListeners.clear();
        dropHeld();
        releaseGlides();
        forgetParked();
        liftShutdown();
    }

    void applyEnabled() {
        if (g_broken || cfg.enabled->value() == g_installed)
            return;
        if (!cfg.enabled->value())
            uninstall();
        else if (!install())
            disableAfterError("turning on", "the drag and work area functions could not be hooked");
    }

    void disableAfterError(const char* where, const char* what) noexcept {
        mars_hypr::turnOffAfterError(PHANDLE, PLUGIN_NAME, g_broken, where, what, uninstall);
    }

    void registerConfig() {
        using namespace Config::Values;
        constexpr mars_hypr::SAimParams AIM_DEFAULTS;
        cfg.enabled    = makeShared<CBoolValue>("plugin:mars_fling2snap:enabled", "a fast release throws a floating window; past a screen edge it parks there", true);
        cfg.response   = makeShared<CFloatValue>("plugin:mars_fling2snap:response", "spring response in seconds (default: the system's throw feel)", sc<float>(FEEL_THROW.response),
                                                 SFloatValueOptions{.min = 0.05F, .max = 2.F});
        cfg.damping    = makeShared<CFloatValue>("plugin:mars_fling2snap:damping", "spring damping ratio, 1 = no overshoot (default: the system's throw feel)",
                                                 sc<float>(FEEL_THROW.damping), SFloatValueOptions{.min = 0.1F, .max = 3.F});
        cfg.carry      = makeShared<CFloatValue>("plugin:mars_fling2snap:carry", "seconds of release speed a throw carries the window", sc<float>(AIM_DEFAULTS.carry), SFloatValueOptions{.min = 0.F, .max = 1.F});
        cfg.throwSpeed = makeShared<CFloatValue>("plugin:mars_fling2snap:throw_speed", "release speed in px/s below which the window just drops", sc<float>(AIM_DEFAULTS.throwSpeed),
                                                 SFloatValueOptions{.min = 0.F, .max = 8000.F});
        cfg.overshoot  = makeShared<CFloatValue>("plugin:mars_fling2snap:overshoot", "most a glide may pass its rest, px", sc<float>(mars_hypr::THROW_OVERSHOOT_PX), SFloatValueOptions{.min = 0.F, .max = 200.F});
        cfg.corner     = makeShared<CFloatValue>("plugin:mars_fling2snap:corner", "share of each edge's ends that captures a corner", sc<float>(AIM_DEFAULTS.corner), SFloatValueOptions{.min = 0.F, .max = 0.49F});
        cfg.side       = makeShared<CFloatValue>("plugin:mars_fling2snap:side", "top and bottom stops sit at side and 1 - side of the width", sc<float>(AIM_DEFAULTS.side),
                                                 SFloatValueOptions{.min = 0.05F, .max = 0.5F});
        cfg.lift       = makeShared<CFloatValue>("plugin:mars_fling2snap:lift", "scale of a held window", 1.02F, SFloatValueOptions{.min = 1.F, .max = 1.2F});
        for (const auto& v : std::initializer_list<SP<IValue>>{cfg.enabled, cfg.response, cfg.damping, cfg.carry, cfg.throwSpeed, cfg.overshoot, cfg.corner, cfg.side, cfg.lift})
            HyprlandAPI::addConfigValueV2(PHANDLE, v);
        mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_fling2snap:reduced_motion");
    }

}

using namespace mars_fling2snap;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland(PLUGIN_NAME);

    registerConfig();

    g_beginHook = mars_hypr::createHook(PHANDLE, PLUGIN_NAME, "dragBegin", "Layout::Supplementary::CDragStateController::dragBegin(", rc<void*>(&onDragBegin));
    g_endHook   = mars_hypr::createHook(PHANDLE, PLUGIN_NAME, "dragEnd", "Layout::Supplementary::CDragStateController::dragEnd(", rc<void*>(&onDragEnd));
    g_areaHook  = mars_hypr::createHook(PHANDLE, PLUGIN_NAME, "recheckWorkArea", "Layout::CSpace::recheckWorkArea(", rc<void*>(&onRecheckWorkArea));
    g_moveHook  = mars_hypr::createHook(PHANDLE, PLUGIN_NAME, "mouseMove", "Layout::Supplementary::CDragStateController::mouseMove(", rc<void*>(&onMouseMove));
    g_sizeHook  = mars_hypr::createHook(PHANDLE, PLUGIN_NAME, "resizeTarget", "Layout::CAlgorithm::resizeTarget(", rc<void*>(&onResizeTarget));

    if (cfg.enabled->value() && !install())
        throw std::runtime_error("[mars-fling2snap] hooking the drag controller and work area failed");

    g_reloadListener  = Event::bus()->m_events.config.reloaded.listen([] { guarded("config reload", [] { applyEnabled(); }); });
    g_refreshListener = Event::bus()->m_events.config.props_refreshed.listen([](bool) { guarded("config change", [] { applyEnabled(); }); });

    return {"mars-fling2snap", "throw floating windows: they glide on a spring and park against screen edges", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_reloadListener.reset();
    g_refreshListener.reset();
    try {
        uninstall();
    } catch (...) {}
}
