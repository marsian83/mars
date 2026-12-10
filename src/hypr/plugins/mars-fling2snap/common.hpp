// mars-fling2snap: shared includes, config handles, the throw feel, the clock and the error guard every part uses.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/plugins/HookSystem.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/config/values/types/FloatValue.hpp>
#include <hyprland/src/config/shared/animation/AnimationTree.hpp>
#include <hyprland/src/config/shared/complex/ComplexDataTypes.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRule.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRuleManager.hpp>
#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/desktop/reserved/ReservedArea.hpp>
#include <hyprland/src/desktop/view/Group.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowGroupMembership.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/layout/LayoutManager.hpp>
#include <hyprland/src/layout/algorithm/Algorithm.hpp>
#include <hyprland/src/layout/supplementary/DragController.hpp>
#include <hyprland/src/layout/space/Space.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include <hyprutils/animation/AnimatedVariable.hpp>
#include <hyprutils/animation/AnimationConfig.hpp>
#include <hyprutils/animation/AnimationManager.hpp>
#include "mars_hypr/guard.hpp"
#include "mars_hypr/spring_curve.hpp"
#include "mars_hypr/throw.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace mars_fling2snap {

    using mars_hypr::eAim;
    using mars_hypr::eParkPlace;
    using mars_hypr::SParkSpot;
    using mars_hypr::SRect;
    using mars_hypr::SVec;

#include "feels.hpp"

    using Clock = std::chrono::steady_clock;

    constexpr const char* PLUGIN_NAME = "mars-fling2snap";

    inline HANDLE PHANDLE  = nullptr;
    inline bool   g_broken = false;

    inline struct SConfig {
        SP<Config::Values::CBoolValue>  enabled;
        SP<Config::Values::CFloatValue> response, damping, carry, throwSpeed, overshoot, corner, side, lift;
    } cfg;

    inline double msBetween(Clock::time_point from, Clock::time_point to) {
        return std::chrono::duration<double, std::milli>(to - from).count();
    }

    inline mars_hypr::SSpring throwSpring() {
        return mars_hypr::springOf(cfg.response->value(), cfg.damping->value());
    }

    void disableAfterError(const char* where, const char* what) noexcept;

    template <typename Fn>
    bool guarded(const char* where, Fn&& fn) noexcept {
        return mars_hypr::guarded(where, std::forward<Fn>(fn), disableAfterError);
    }

}
