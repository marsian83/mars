// mars-float: shared includes, the option, constants and the window facts every part asks.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/ipc/s2/S2.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/config/values/types/ColorValue.hpp>
#include <hyprland/src/config/values/types/StringValue.hpp>
#include <hyprland/src/config/shared/actions/ConfigActions.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowBackend.hpp>
#include <hyprland/src/desktop/view/window/WindowMetadata.hpp>
#include <hyprland/src/desktop/view/window/WindowFullscreenPolicy.hpp>
#include <hyprland/src/desktop/view/window/WindowGroupMembership.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/desktop/history/WindowHistoryTracker.hpp>
#include <hyprland/src/desktop/rule/Engine.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRule.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRuleApplicator.hpp>
#include <hyprland/src/helpers/TagKeeper.hpp>
#include <hyprland/src/layout/LayoutManager.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/layout/target/WindowTarget.hpp>
#include <hyprland/src/layout/space/Space.hpp>
#include <hyprland/src/layout/supplementary/DragController.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/state/workspace/State.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include "mars_hypr/float_place.hpp"
#include "mars_hypr/guard.hpp"

#include <algorithm>
#include <cmath>
#include <optional>
#include <ranges>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace mars_float {

    inline constexpr const char* PLUGIN_NAME = "mars-float";

    inline const std::string FLOATED_TAG = "mars-float-floated";
    inline const std::string LAYOUT_RULE = "mars-floating-layout";

    namespace float_place = mars_hypr::float_place;
    using mars_hypr::float_place::CASCADE_STEP_PX;
    using mars_hypr::float_place::clampInto;

    inline HANDLE PHANDLE  = nullptr;
    inline bool   g_broken = false;

    inline struct SConfig {
        SP<Config::Values::CStringValue> workspaces;
        SP<Config::Values::CBoolValue>   edges;
        SP<Config::Values::CColorValue>  accent;
        SP<Config::Values::CColorValue>  bg;
        SP<Config::Values::CColorValue>  fg;
    } cfg;

    void disableAfterError(const char* where, const char* what) noexcept;

    template <typename Fn>
    bool guarded(const char* where, Fn&& fn) noexcept {
        return mars_hypr::guarded(where, std::forward<Fn>(fn), disableAfterError);
    }

    inline CBox goalBox(const PHLWINDOW& w) {
        return w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
    }

    inline bool isFullscreen(const PHLWINDOW& w, std::optional<Fullscreen::eFullscreenMode> mode = std::nullopt) {
        return Fullscreen::controller()->isFullscreen(w, mode);
    }

    inline Fullscreen::eFullscreenMode fillOf(const PHLWINDOW& w) {
        return Fullscreen::controller()->getFullscreenModes(w).internal;
    }

    inline void setFilled(const PHLWINDOW& w, bool filled) {
        Fullscreen::controller()->setFullscreenMode(w, filled ? Fullscreen::FSMODE_MAXIMIZED : Fullscreen::FSMODE_NONE);
    }

    inline bool isPinned(const PHLWINDOW& w) {
        return sc<bool>(w->m_state & Desktop::View::WINDOW_STATE_PINNED);
    }

    inline bool isOverrideRedirect(const PHLWINDOW& w) {
        return w->backend().isX11() && w->backend().traits().overrideRedirect;
    }

    inline bool floatedByMode(const PHLWINDOW& w) {
        return w->m_ruleApplicator->m_tagKeeper.isTagged(FLOATED_TAG, true);
    }

    inline void markFloatedByMode(const PHLWINDOW& w, bool floated) {
        std::ignore = Config::Actions::tag((floated ? "+" : "-") + FLOATED_TAG, w);
    }

    inline std::optional<CBox> usableArea(const PHLWINDOW& w) {
        const auto MONITOR = w->m_workspace ? w->m_workspace->m_monitor.lock() : w->m_monitor.lock();
        if (!MONITOR)
            return std::nullopt;
        return MONITOR->logicalBoxMinusReserved();
    }

    inline bool whollyIn(const CBox& box, const CBox& area) {
        return box.x >= area.x && box.y >= area.y && box.x + box.w <= area.x + area.w && box.y + box.h <= area.y + area.h;
    }

    inline constexpr double SAME_PX       = 1.0;
    inline constexpr double APP_RESIZE_PX = 32.0;

    inline bool near(const Vector2D& a, const Vector2D& b, double px = SAME_PX) {
        return std::abs(a.x - b.x) <= px && std::abs(a.y - b.y) <= px;
    }

    // Apps round their size to a grid, so a window is still where it was put with a slightly other size.
    inline bool leftAt(const CBox& box, const CBox& given) {
        return near(box.pos(), given.pos()) && near(box.size(), given.size(), APP_RESIZE_PX);
    }

    inline std::vector<PHLWINDOW> windowsOn(const PHLWORKSPACE& ws) {
        std::vector<PHLWINDOW> found;
        for (const auto& w : Desktop::windowState()->windows())
            if (w && w->mapped() && w->m_workspace == ws && !isOverrideRedirect(w))
                found.push_back(w);
        return found;
    }

}
