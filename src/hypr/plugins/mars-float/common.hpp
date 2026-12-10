// mars-float: shared includes, the option, constants and the window facts every part asks.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/ipc/s2/S2.hpp>
#include <hyprland/src/config/values/types/StringValue.hpp>
#include <hyprland/src/config/shared/actions/ConfigActions.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowBackend.hpp>
#include <hyprland/src/desktop/view/window/WindowMetadata.hpp>
#include <hyprland/src/desktop/view/window/WindowGroupMembership.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/desktop/history/WindowHistoryTracker.hpp>
#include <hyprland/src/desktop/rule/Engine.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRule.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRuleApplicator.hpp>
#include <hyprland/src/helpers/TagKeeper.hpp>
#include <hyprland/src/layout/LayoutManager.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/layout/space/Space.hpp>
#include <hyprland/src/layout/supplementary/DragController.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/state/workspace/State.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include "mars_hypr/guard.hpp"

#include <algorithm>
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

    inline constexpr double CASCADE_STEP_PX = 32.0;

    inline HANDLE PHANDLE  = nullptr;
    inline bool   g_broken = false;

    inline struct SConfig {
        SP<Config::Values::CStringValue> workspaces;
    } cfg;

    void disableAfterError(const char* where, const char* what) noexcept;

    template <typename Fn>
    bool guarded(const char* where, Fn&& fn) noexcept {
        return mars_hypr::guarded(where, std::forward<Fn>(fn), disableAfterError);
    }

    inline CBox goalBox(const PHLWINDOW& w) {
        return w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
    }

    inline bool isFullscreen(const PHLWINDOW& w) {
        return Fullscreen::controller()->isFullscreen(w);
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

    inline CBox clampInto(const CBox& box, const CBox& area) {
        const double W = std::min(box.w, area.w);
        const double H = std::min(box.h, area.h);
        return CBox{std::clamp(box.x, area.x, area.x + area.w - W), std::clamp(box.y, area.y, area.y + area.h - H), W, H};
    }

    inline std::vector<PHLWINDOW> windowsOn(const PHLWORKSPACE& ws) {
        std::vector<PHLWINDOW> found;
        for (const auto& w : Desktop::windowState()->windows())
            if (w && w->mapped() && w->m_workspace == ws && !isOverrideRedirect(w))
                found.push_back(w);
        return found;
    }

}
