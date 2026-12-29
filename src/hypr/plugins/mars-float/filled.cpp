#include "filled.hpp"
#include "modes.hpp"
#include "stacking.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/reach.hpp"

#include <hyprland/src/animation/WorkspaceAnimationController.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/shared/monitor/MonitorRuleManager.hpp>
#include <hyprland/src/desktop/state/LayerState.hpp>
#include <hyprland/src/desktop/view/Group.hpp>
#include <hyprland/src/desktop/view/LayerSurface.hpp>
#include <hyprland/src/managers/fullscreen/handler/FullscreenHandler.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>

#include <chrono>
#include <cmath>
#include <unordered_map>

namespace mars_float {
    using SModesByTarget = std::unordered_map<WP<Layout::ITarget>, Fullscreen::SFullscreenMode>;
    using SFsTargets     = mars_hypr::SPrivate<struct FsTargets, SModesByTarget Fullscreen::IFullscreenHandler::*>;
}

template struct mars_hypr::SReach<mars_float::SFsTargets, &Fullscreen::IFullscreenHandler::m_fsTargets>;

namespace mars_float {

    namespace {

        using Fullscreen::CFullscreenController;
        using Fullscreen::eFullscreenMode;
        using Fullscreen::eFullscreenMutationContext;
        using Fullscreen::IFullscreenHandler;

        using SetModeFn    = void (*)(CFullscreenController*, PHLWINDOW, std::optional<eFullscreenMode>, std::optional<eFullscreenMode>, std::optional<bool>,
                                      eFullscreenMutationContext);
        using GetFrontFn   = SP<Layout::ITarget> (*)(IFullscreenHandler*, std::optional<bool>);
        using SyncSizeFn   = void (*)(IFullscreenHandler*);
        using ClearAboveFn = void (*)(IFullscreenHandler*, std::optional<SP<Layout::ITarget>>);
        using SteadyClock  = std::chrono::steady_clock;

        constexpr auto   LOOK_EVERY   = std::chrono::milliseconds(30);
        constexpr auto   LONGEST_GROW = std::chrono::seconds(2);
        constexpr double SAME_PX      = 1.0;

        struct SHooks {
            CFunctionHook* setMode    = nullptr;
            CFunctionHook* getFront   = nullptr;
            CFunctionHook* syncSize   = nullptr;
            CFunctionHook* clearAbove = nullptr;
        };

        struct SShown {
            PHLWORKSPACEREF workspace;
            PHLWINDOWREF    front;
        };

        struct SCovered {
            PHLWINDOWREF            window;
            SteadyClock::time_point until;
        };

        struct SChange {
            bool         onlyMakesRoom = false;
            PHLWORKSPACE workspace     = nullptr;
            bool         wasFilled     = false;
        };

        SHooks                g_hooks;
        bool                  g_layering = false;
        PHLWINDOWREF          g_filling;
        PHLWINDOWREF          g_opening;
        std::vector<SShown>   g_shown;
        std::vector<SCovered> g_covered;
        SP<CEventLoopTimer>   g_coverTimer;

        struct SFilling {
            explicit SFilling(const PHLWINDOW& w) : before(g_filling) {
                g_filling = w;
            }
            ~SFilling() {
                g_filling = before;
            }
            SFilling(const SFilling&)            = delete;
            SFilling& operator=(const SFilling&) = delete;

            PHLWINDOWREF before;
        };

        PHLANIMVAR<float>& coveredAlpha(const PHLWINDOW& w) {
            return w->presentation().alpha(Desktop::View::WINDOW_ALPHA_FULLSCREEN);
        }

        bool canLayer(const PHLWINDOW& w) {
            return w->mapped() && w->isFloating() && onFloatingWorkspace(w);
        }

        PHLWINDOW lastShown(const PHLWORKSPACE& ws) {
            const auto IT = std::ranges::find_if(g_shown, [&](const SShown& s) { return s.workspace == ws; });
            return IT == g_shown.end() ? nullptr : IT->front.lock();
        }

        void noteShown(const PHLWORKSPACE& ws, const PHLWINDOW& front) {
            std::erase_if(g_shown, [&](const SShown& s) { return s.workspace.expired() || s.workspace == ws; });
            if (front)
                g_shown.push_back({.workspace = ws, .front = front});
        }

        void followOrder(const PHLWINDOW& front) {
            const auto WINDOWS = Desktop::windowState()->windows();
            bool       over    = false;
            for (const auto& w : WINDOWS) {
                over = over || w == front;
                if (!w || w->m_workspace != front->m_workspace || isPinned(w))
                    continue;
                w->fullscreenPolicy().setAllowedOverFullscreen(over);
                w->updateFullscreenInputState();
            }
        }

        void putLayersUnder(const PHLMONITORREF& monitor) {
            for (const auto& ls : Desktop::layerState()->layers())
                if (ls && ls->m_monitor == monitor)
                    ls->m_flags &= ~Desktop::View::LAYER_FLAG_ABOVE_FULLSCREEN;
        }

        CBox filledBox(const PHLWINDOW& w, const PHLMONITOR& monitor) {
            CBox box = fillOf(w) == Fullscreen::FSMODE_FULLSCREEN ? monitor->logicalBox() : w->m_workspace->space()->workArea(true);
            box.round();
            if (fillOf(w) == Fullscreen::FSMODE_FULLSCREEN)
                return box;
            const auto RESERVED = w->getFullWindowReservedArea();
            return CBox{box.pos() + RESERVED.topLeft, box.size() - (RESERVED.topLeft + RESERVED.bottomRight)};
        }

        bool near(const Vector2D& a, const Vector2D& b) {
            return std::abs(a.x - b.x) <= SAME_PX && std::abs(a.y - b.y) <= SAME_PX;
        }

        bool fillsItsBox(const PHLWINDOW& w) {
            const auto MONITOR = w->m_workspace->m_monitor.lock();
            if (!MONITOR || !w->m_workspace->space())
                return true;
            const auto SHOWN  = w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_CURRENT);
            const auto FILLED = filledBox(w, MONITOR);
            return near(SHOWN.pos(), FILLED.pos()) && near(SHOWN.size(), FILLED.size());
        }

        bool settling(const PHLWINDOW& w) {
            return w == g_opening.lock() || w->presentation().alpha(Desktop::View::WINDOW_ALPHA_FADE)->isBeingAnimated() || !fillsItsBox(w);
        }

        PHLWINDOW nextUnder(const PHLWINDOW& front) {
            PHLWINDOW next;
            for (const auto& w : Desktop::windowState()->windows()) {
                if (w == front)
                    break;
                if (w && w->m_workspace == front->m_workspace && w->isFloating() && !w->isHidden() && isFullscreen(w))
                    next = w;
            }
            return next;
        }

        void keepNextInSight(const PHLWINDOW& front) {
            const auto NEXT = settling(front) ? nextUnder(front) : nullptr;
            if (!NEXT || !g_coverTimer)
                return;
            coveredAlpha(NEXT)->setValueAndWarp(1.F);
            std::erase_if(g_covered, [&](const SCovered& c) { return c.window == NEXT; });
            g_covered.push_back({.window = NEXT, .until = SteadyClock::now() + LONGEST_GROW});
            g_coverTimer->updateTimeout(LOOK_EVERY);
        }

        bool oneAboveSettles(const PHLWINDOW& w) {
            bool above = false;
            for (const auto& other : Desktop::windowState()->windows()) {
                if (above && other && other->m_workspace == w->m_workspace && other->mapped() && other->isFloating() && !other->isHidden() && isFullscreen(other) &&
                    settling(other))
                    return true;
                above = above || other == w;
            }
            return false;
        }

        void hideCovered() {
            std::erase_if(g_covered, [](const SCovered& c) {
                const auto W = c.window.lock();
                if (!W || !W->mapped() || !W->m_workspace)
                    return true;
                if (SteadyClock::now() < c.until && oneAboveSettles(W))
                    return false;
                *coveredAlpha(W) = W->isBlockedByFullscreen() ? 0.F : 1.F;
                return true;
            });
            if (!g_covered.empty() && g_coverTimer)
                g_coverTimer->updateTimeout(LOOK_EVERY);
        }

        void offerScanout(const PHLWINDOW& w, const PHLMONITOR& monitor) {
            static auto PDIRECTSCANOUT = CConfigValue<Config::INTEGER>("render:direct_scanout");
            if (*PDIRECTSCANOUT != 1 && !(*PDIRECTSCANOUT == 2 && w->getContentType() == NContentType::CONTENT_TYPE_GAME))
                return;
            if (const auto SURFACE = w->getSolitaryResource())
                g_pHyprRenderer->setSurfaceScanoutMode(SURFACE, monitor);
        }

        void tellMonitor(const PHLWORKSPACE& ws, const PHLWINDOW& front, const PHLWINDOW& before, const PHLWINDOW& changed) {
            const auto MONITOR = ws->m_monitor.lock();
            if (!MONITOR)
                return;
            if (before && before != front && isFullscreen(before))
                offerScanout(before, nullptr);
            if (front != before && front != changed)
                offerScanout(front, MONITOR);
            Config::monitorRuleMgr()->ensureVRR(MONITOR);
            ws->updateWindows();
            g_pInputManager->recheckIdleInhibitorStatus();
            g_pHyprRenderer->damageMonitor(MONITOR);
        }

        bool inUse(const PHLWINDOW& w) {
            const auto FOCUSED = Desktop::focusState()->window();
            const auto GROUP   = w->grouping().group();
            return FOCUSED && (FOCUSED == w || (GROUP && GROUP->has(FOCUSED)));
        }

        bool comesAfter(const PHLWINDOW& w, const PHLWINDOW& other) {
            const auto& WINDOWS = Desktop::windowState()->windows();
            return std::ranges::find(WINDOWS, w) > std::ranges::find(WINDOWS, other);
        }

        void keepInUseInFront(const PHLWINDOW& filling) {
            if (inUse(filling)) {
                Desktop::windowState()->raise(filling);
                return;
            }
            const auto FOCUSED = Desktop::focusState()->window();
            if (FOCUSED && FOCUSED->m_workspace == filling->m_workspace && canLayer(FOCUSED) && !isPinned(FOCUSED) && comesAfter(filling, FOCUSED))
                Desktop::windowState()->raise(FOCUSED);
        }

        bool wouldFill(const PHLWINDOW& w, std::optional<eFullscreenMode> internal, std::optional<eFullscreenMode> client) {
            const auto WANTED = internal.value_or(client.value_or(Fullscreen::FSMODE_NONE));
            return WANTED != Fullscreen::FSMODE_NONE && WANTED != fillOf(w);
        }

        bool makesRoomFor(const PHLWINDOW& w, const PHLWINDOW& coming) {
            return coming && coming != w && coming->m_workspace == w->m_workspace && onFloatingWorkspace(coming) && !isFullscreen(coming);
        }

        SChange beforeChange(const PHLWINDOW& w, std::optional<eFullscreenMode> internal, std::optional<eFullscreenMode> client) {
            if (!canLayer(w))
                return {};
            if (internal == Fullscreen::FSMODE_NONE && !client && (makesRoomFor(w, g_filling.lock()) || makesRoomFor(w, g_opening.lock())))
                return {.onlyMakesRoom = true};
            if (!lastShown(w->m_workspace))
                noteShown(w->m_workspace, filledOn(w->m_workspace));
            if (wouldFill(w, internal, client))
                keepInUseInFront(w);
            return {.workspace = w->m_workspace, .wasFilled = isFullscreen(w)};
        }

        void onSetFullscreenMode(CFullscreenController* self, const PHLWINDOW window, std::optional<eFullscreenMode> internal, std::optional<eFullscreenMode> client,
                                 std::optional<bool> layoutAware, eFullscreenMutationContext context) {
            const auto ORIGINAL = reinterpret_cast<SetModeFn>(g_hooks.setMode->m_original);
            SChange    change;
            if (window && !g_broken)
                guarded("a window about to fill", [&] { change = beforeChange(window, internal, client); });
            if (change.onlyMakesRoom && !g_broken)
                return;

            {
                const SFilling FILLING{window};
                ORIGINAL(self, window, internal, client, layoutAware, context);
            }

            if (change.workspace && !g_broken)
                guarded("a window that filled", [&] {
                    if (change.wasFilled || isFullscreen(window))
                        showFront(change.workspace, window);
                });
        }

        void eachFilled(IFullscreenHandler& handler, const auto& fn) {
            for (const auto& [target, modes] : handler.*reach(SFsTargets{}))
                if (target && modes.internal != Fullscreen::FSMODE_NONE)
                    fn(target);
        }

        bool severalFilled(IFullscreenHandler& handler) {
            size_t filled = 0;
            eachFilled(handler, [&](const auto&) { ++filled; });
            return filled > 1;
        }

        SP<Layout::ITarget> frontOf(IFullscreenHandler& handler) {
            static std::vector<const Desktop::View::CWindow*> filled;
            filled.clear();
            eachFilled(handler, [](const auto& target) { filled.push_back(target->window().get()); });
            for (const auto& w : Desktop::windowState()->windows() | std::views::reverse)
                if (w && std::ranges::contains(filled, w.get()) && !w->isHidden())
                    return w->windowTarget();
            return nullptr;
        }

        SP<Layout::ITarget> onGetFullscreen(IFullscreenHandler* self, std::optional<bool> covering) {
            try {
                if (const auto FRONT = severalFilled(*self) ? frontOf(*self) : nullptr)
                    return FRONT;
            } catch (const std::exception&) {}
            return reinterpret_cast<GetFrontFn>(g_hooks.getFront->m_original)(self, covering);
        }

        void sizeEveryFilled(IFullscreenHandler& handler) {
            std::vector<SP<Layout::ITarget>> filled;
            eachFilled(handler, [&](const auto& target) { filled.push_back(target.lock()); });
            for (const auto& target : filled) {
                const auto W       = target->window();
                const auto MONITOR = W && W->m_workspace && W->m_workspace->space() ? W->m_workspace->m_monitor.lock() : nullptr;
                if (MONITOR && goalBox(W) != filledBox(W, MONITOR))
                    handler.setTargetSizeAndPosition(target);
            }
        }

        void onSyncSize(IFullscreenHandler* self) {
            bool done = false;
            if (!g_broken && severalFilled(*self))
                done = guarded("resizing filled windows", [&] { sizeEveryFilled(*self); });
            if (!done)
                reinterpret_cast<SyncSizeFn>(g_hooks.syncSize->m_original)(self);
        }

        bool orderUnder(IFullscreenHandler& handler) {
            const auto TARGET = handler.getFullscreen();
            const auto FRONT  = TARGET ? TARGET->window() : nullptr;
            if (!FRONT || !canLayer(FRONT))
                return false;
            followOrder(FRONT);
            putLayersUnder(FRONT->m_workspace->m_monitor);
            return true;
        }

        void onClearAbove(IFullscreenHandler* self, std::optional<SP<Layout::ITarget>> covering) {
            bool done = false;
            if (!g_broken)
                guarded("ordering windows under a filled one", [&] { done = orderUnder(*self); });
            if (!done)
                reinterpret_cast<ClearAboveFn>(g_hooks.clearAbove->m_original)(self, covering);
        }

        SHooks makeHooks() {
            const auto HOOK = [](const char* name, const char* wanted, void* to) { return mars_hypr::createHook(PHANDLE, PLUGIN_NAME, name, wanted, to); };
            return {
                .setMode    = HOOK("setFullscreenMode", "Fullscreen::CFullscreenController::setFullscreenMode(", reinterpret_cast<void*>(&onSetFullscreenMode)),
                .getFront   = HOOK("getFullscreen", "Fullscreen::IFullscreenHandler::getFullscreen(", reinterpret_cast<void*>(&onGetFullscreen)),
                .syncSize   = HOOK("syncTargetSizeAndPosition", "Fullscreen::IFullscreenHandler::syncTargetSizeAndPosition(", reinterpret_cast<void*>(&onSyncSize)),
                .clearAbove = HOOK("setNoMembersAboveFullscreen", "Fullscreen::IFullscreenHandler::setNoMembersAboveFullscreen(", reinterpret_cast<void*>(&onClearAbove)),
            };
        }

        bool hookIn() {
            try {
                if (!g_hooks.setMode)
                    g_hooks = makeHooks();
                return mars_hypr::hookSet({g_hooks.setMode, g_hooks.getFront, g_hooks.syncSize, g_hooks.clearAbove});
            } catch (const std::exception&) { return false; }
        }

        void restoreAllBut(const PHLWINDOW& front) {
            bool restored = false;
            for (const auto& w : windowsOn(front->m_workspace)) {
                if (w == front || !w->isFloating() || !isFullscreen(w))
                    continue;
                setFilled(w, false);
                restored = true;
            }
            if (restored)
                Animation::Workspace::setFullscreenFadeAnimation(front->m_workspace, Animation::Workspace::ANIMATION_TYPE_IN);
        }

    }

    void startLayering() {
        if (g_layering)
            return;
        g_layering = hookIn();
        if (!g_layering) {
            HyprlandAPI::addNotification(PHANDLE, "[mars-float] could not hook Hyprland's fullscreen code; maximizing a window restores the one maximized before it",
                                         CHyprColor{1.0, 0.3, 0.3, 1.0}, 5000);
            return;
        }
        g_coverTimer = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
            if (!g_broken)
                guarded("hiding a covered window", [] { hideCovered(); });
        }, nullptr);
        g_pEventLoopManager->addTimer(g_coverTimer);
    }

    void stopLayering() {
        if (!g_layering)
            return;
        mars_hypr::unhookSet({g_hooks.setMode, g_hooks.getFront, g_hooks.syncSize, g_hooks.clearAbove});
        g_layering = false;
        if (g_coverTimer)
            g_pEventLoopManager->removeTimer(g_coverTimer);
        g_coverTimer.reset();
        g_opening.reset();
        g_shown.clear();
        g_covered.clear();
    }

    void openingNow(const PHLWINDOW& w) {
        g_opening = w;
    }

    void showFront(const PHLWORKSPACE& ws, const PHLWINDOW& changed) {
        if (!g_layering || !ws)
            return;
        const auto FRONT    = filledOn(ws);
        const auto BEFORE   = lastShown(ws);
        const bool RESTORED = changed && !isFullscreen(changed);
        noteShown(ws, FRONT);
        if (!FRONT || (FRONT == BEFORE && !RESTORED) || (!BEFORE && FRONT == changed))
            return;

        if (FRONT != BEFORE) {
            followOrder(FRONT);
            if (fillOf(FRONT) == Fullscreen::FSMODE_FULLSCREEN)
                putLayersUnder(ws->m_monitor);
        }
        Animation::Workspace::setFullscreenFadeAnimation(ws, Animation::Workspace::ANIMATION_TYPE_IN);
        coveredAlpha(FRONT)->setValueAndWarp(1.F);
        keepNextInSight(FRONT);
        tellMonitor(ws, FRONT, BEFORE, changed);
    }

    void keepFrontOnly(const PHLWORKSPACE& ws) {
        if (!g_layering || !ws)
            return;
        noteShown(ws, nullptr);
        const auto FRONT = Fullscreen::controller()->getFullscreenWindow(ws);
        if (FRONT && FRONT->isFloating())
            restoreAllBut(FRONT);
    }

    void keepFrontOnlyEverywhere() {
        for (const auto& ws : State::Workspace::state()->workspacesCopy())
            keepFrontOnly(ws);
    }

}
