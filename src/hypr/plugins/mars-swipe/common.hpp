// Shared pieces of mars-swipe: includes, constants, config handles, state types and the small helpers every part uses.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/Compositor.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/config/values/types/FloatValue.hpp>
#include <hyprland/src/config/shared/animation/AnimationTree.hpp>
#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/helpers/signal/Signal.hpp>
#include <hyprland/src/managers/input/trackpad/GestureTypes.hpp>
#include <hyprland/src/managers/input/trackpad/gestures/ITrackpadGesture.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/state/WorkspaceState.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include <hyprutils/animation/AnimatedVariable.hpp>
#include <hyprutils/animation/AnimationConfig.hpp>
#include <hyprutils/animation/AnimationManager.hpp>
#include <aquamarine/input/Input.hpp>

#define private public
#include <hyprland/src/managers/input/UnifiedWorkspaceSwipeGesture.hpp>
#include <hyprland/src/managers/input/trackpad/gestures/WorkspaceSwipeGesture.hpp>
#undef private

#include <fcntl.h>
#include <linux/input.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include <algorithm>
#include <array>
#include <cerrno>
#include <cmath>
#include <cstdint>
#include <ctime>
#include <deque>
#include <numbers>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

using Hyprutils::Animation::CBaseAnimatedVariable;
using Hyprutils::Animation::SAnimationPropertyConfig;

namespace mars_swipe {

#include "feels.hpp"

constexpr const char* SPRING_NAME     = "mars_swipe";
constexpr const char* SPRING_CURVE    = "spring:mars_swipe";
constexpr double      RUBBER          = 0.55;
constexpr double      VELOCITY_WINDOW = 70.0;
constexpr double      REST_START      = 20.0;
constexpr double      REST_SPAN       = 60.0;
constexpr double      MAX_PAGES_PER_S = 20.0;
constexpr double      MAX_PROGRESS_V  = 80.0;
constexpr double      FLOOR_PROGRESS  = 0.02;
constexpr double      FLICK_SPEED     = 1.2;
constexpr double      FLICK_MM_S      = 100.0;
constexpr float       DEFAULT_PAGE_MM = 32.F;
constexpr double      HOME_OVERSHOOT  = 0.0017;
constexpr double      PAGE_OVERSHOOT  = 0.0033;

inline HANDLE         PHANDLE      = nullptr;

inline SP<Config::Values::CBoolValue>  g_enabled;
inline SP<Config::Values::CFloatValue> g_response;
inline SP<Config::Values::CFloatValue> g_dampingRatio;
inline SP<Config::Values::CFloatValue> g_projection;
inline SP<Config::Values::CFloatValue> g_stretch;
inline SP<Config::Values::CFloatValue> g_pageMm;

struct SSample {
    uint32_t time;
    double   position;
};

struct SSwipe {
    bool                active  = false;
    uint64_t            session = 0;
    double              raw     = 0;
    double              finger  = 0;
    bool                caught  = false;
    int                 caughtSign = 0;
    bool                edge       = false;
    bool                beyond     = false;
    bool                evdev      = false;
    bool                onStrip    = false;
    bool                fades      = false;
    uint32_t            fingers    = 0;
    Vector2D            gain;
    std::deque<SSample> samples;
};

struct STouch {
    int id = -1;
    int x  = 0;
    int y  = 0;
};

struct SPad {
    int                 fd     = -1;
    wl_event_source*    source = nullptr;
    std::string         node;
    std::vector<STouch> slots;
    double              resX    = 1;
    double              resY    = 1;
    bool                watched = false;
    std::vector<STouch> last;
};

struct STracked {
    PHLWORKSPACEREF               workspace;
    WP<CBaseAnimatedVariable>     var;
    SP<SAnimationPropertyConfig>  config;
    std::string                   originalName;
    SP<SAnimationPropertyConfig>  original;
    bool                          rubber = false;
};


inline SSwipe                g_swipe;
inline std::vector<STracked> g_tracked;
inline SPad                  g_pad;

inline int sign(double v) {
    return v < 0 ? -1 : (v > 0 ? 1 : 0);
}

inline PHLWORKSPACE neighbor(const CUnifiedWorkspaceSwipeGesture& uni) {
    for (const auto& p : uni.m_participants) {
        if (const auto WS = p.workspace.lock(); WS && WS != uni.m_workspaceBegin)
            return WS;
    }
    return nullptr;
}

inline double stretchLimit(double page) {
    return std::max<double>(g_stretch->value(), 0.01) * page;
}

inline double rubber(double x, double page) {
    const double A = std::abs(x);
    const double L = stretchLimit(page);
    return sign(x) * RUBBER * A * L / (L + RUBBER * A);
}

inline double rubberSlope(double x, double page) {
    const double L = stretchLimit(page);
    const double D = L + RUBBER * std::abs(x);
    return RUBBER * L * L / (D * D);
}

inline double unrubber(double y, double page) {
    const double L = stretchLimit(page);
    const double A = std::min(std::abs(y), L * 0.99);
    return sign(y) * A * L / (RUBBER * (L - A));
}

inline bool verticalStyle(const PHLWORKSPACE& ws) {
    const auto& STYLE = ws->m_renderOffset->getStyle();
    return STYLE == "slidevert" || STYLE.starts_with("slidefadevert");
}

inline double axis(const Vector2D& v, bool vertical) {
    return vertical ? v.y : v.x;
}

inline Vector2D onAxis(double v, bool vertical) {
    return vertical ? Vector2D{0.0, v} : Vector2D{v, 0.0};
}

inline double swipeDistance() {
    static auto PDIST = CConfigValue<Config::INTEGER>("gestures:workspace_swipe_distance");
    return std::clamp<double>(*PDIST, 1.0, UINT32_MAX);
}

inline double pageSize(const PHLMONITOR& mon, bool vertical) {
    static auto PGAP = CConfigValue<Config::INTEGER>("general:gaps_workspaces");
    return axis(mon->m_size, vertical) + *PGAP;
}

inline bool swipeForever() {
    static auto PFOREVER = CConfigValue<Config::INTEGER>("gestures:workspace_swipe_forever");
    return *PFOREVER;
}

inline bool inverted() {
    static auto PINVERT = CConfigValue<Config::INTEGER>("gestures:workspace_swipe_invert");
    return *PINVERT;
}

inline double cancelRatio() {
    static auto PRATIO = CConfigValue<Config::FLOAT>("gestures:workspace_swipe_cancel_ratio");
    return *PRATIO;
}
inline bool sessionLive() {
    return g_swipe.active && g_enabled->value() && g_pUnifiedWorkspaceSwipe && g_pUnifiedWorkspaceSwipe->sessionID() == g_swipe.session &&
        g_pUnifiedWorkspaceSwipe->isGestureInProgress();
}

inline bool sessionMatches(CWorkspaceSwipeGesture* self) {
    return self->m_sessionID && self->m_sessionID == g_swipe.session && sessionLive();
}

inline double pageMm() {
    return std::max<double>(g_pageMm->value(), 1.0);
}

inline double flickPagesPerS() {
    return g_swipe.evdev ? FLICK_MM_S / pageMm() : FLICK_SPEED;
}

}
