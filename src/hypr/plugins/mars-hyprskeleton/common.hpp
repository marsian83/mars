#pragma once
// Shared by every part: includes, config handles, constants and small helpers.

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/ipc/s2/S2.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowBackend.hpp>
#include <hyprland/src/desktop/view/window/WindowMetadata.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/desktop/view/window/WindowGroupMembership.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/layout/LayoutManager.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/layout/target/WindowTarget.hpp>
#include <hyprland/src/layout/space/Space.hpp>
#include <hyprland/src/layout/algorithm/Algorithm.hpp>
#include <hyprland/src/layout/algorithm/TiledAlgorithm.hpp>
#include <hyprland/src/layout/algorithm/tiled/scrolling/ScrollingAlgorithm.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include <hyprland/src/state/workspace/Resolver.hpp>
#include <hyprland/src/state/workspace/State.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/values/types/ColorValue.hpp>
#include <hyprland/src/config/values/types/FloatValue.hpp>
#include <hyprland/src/config/values/types/StringValue.hpp>
#include <hyprland/src/config/shared/complex/ComplexDataTypes.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRuleManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/Texture.hpp>
#include <hyprland/src/render/scene/SceneSelection.hpp>
#include <hyprland/src/render/pass/RectPassElement.hpp>
#include <hyprland/src/render/pass/BorderPassElement.hpp>
#include <hyprland/src/render/pass/TexPassElement.hpp>
#include <hyprland/src/render/decorations/AnimatedDecorationGradient.hpp>
#include <hyprland/src/render/decorations/CHyprBorderDecoration.hpp>
#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/config/shared/animation/AnimationTree.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/config/shared/actions/ConfigActions.hpp>
#include <hyprland/src/desktop/rule/Engine.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRule.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRuleApplicator.hpp>
#include <hyprland/src/helpers/math/Expression.hpp>
#include <hyprland/src/helpers/TagKeeper.hpp>
#include <hyprland/src/desktop/history/WindowHistoryTracker.hpp>
#include <hyprland/src/plugins/PluginSystem.hpp>
#include <hyprgraphics/image/Image.hpp>
#include <lua.hpp>

#include <algorithm>
#include <charconv>
#include <cmath>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <ranges>
#include <regex>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <typeinfo>
#include <unordered_map>
#include <unistd.h>
#include <vector>

namespace mars_hyprskeleton {

#include "feels.hpp"

inline HANDLE PHANDLE = nullptr;

constexpr double ICON_PX      = 72;
constexpr double TILE_RADIUS  = 18;
constexpr double LETTER_PX    = 34;
constexpr double CAPTION_PX   = 19;
constexpr double CAPTION_LINE = 1.4;
constexpr double CAPTION_GAP  = 18;
constexpr double CAPTION_A    = 0.75;
constexpr double TILE_A       = 0.12;
constexpr double FROM_SCALE   = 0.90;
constexpr double SETTLE_MS    = 400;
constexpr double LAYER_WAIT_MS = 2000;
constexpr int    RETRY_MS     = 30;
constexpr double GUESS_W      = 0.60;
constexpr double GUESS_H      = 0.65;
constexpr size_t SIZES_KEPT   = 64;
inline const std::string MARS_FLOAT_RULE = "mars-floating-layout";

inline struct SConfig {
    SP<Config::Values::CColorValue>  bg;
    SP<Config::Values::CColorValue>  fg;
    SP<Config::Values::CFloatValue>  glassAlpha;
    SP<Config::Values::CStringValue> font;
} cfg;

inline CHyprColor colorOf(const SP<Config::Values::CColorValue>& v, double alpha) {
    CHyprColor c{sc<uint64_t>(v->value())};
    c.a *= alpha;
    return c;
}

inline double spring(SFeel feel, double ms) {
    if (ms <= 0)
        return 0;
    const double T = ms / 1000, W = 2 * M_PI / feel.response, Z = feel.damping;
    if (Z >= 1)
        return 1 - std::exp(-W * T) * (1 + W * T);
    const double WD = W * std::sqrt(1 - Z * Z);
    return 1 - std::exp(-Z * W * T) * (std::cos(WD * T) + (Z * W / WD) * std::sin(WD * T));
}

inline double settleMs(SFeel feel) {
    for (double ms = 0; ms < 5000; ms += 4)
        if (std::abs(1 - spring(feel, ms)) < 1e-3 && std::abs(1 - spring(feel, ms + 40)) < 1e-3)
            return ms + 40;
    return 5000;
}

inline double sinceMs(const Time::steady_tp& from, const Time::steady_tp& now) {
    return std::chrono::duration<double, std::milli>(now - from).count();
}

inline void post(const std::string& data) {
    if (const auto& s = IPC::Socket2::sock())
        s->postEvent({.event = "hyprskeleton", .data = data});
}

inline std::string boxText(const CBox& b) {
    return std::format("{},{},{},{}", sc<int>(b.x), sc<int>(b.y), sc<int>(b.w), sc<int>(b.h));
}

inline PHLWORKSPACE frontWorkspace(const PHLMONITOR& mon) {
    return mon->m_activeSpecialWorkspace ? mon->m_activeSpecialWorkspace : mon->m_activeWorkspace;
}

inline int borderSize() {
    static auto PBORDER = CConfigValue<Config::INTEGER>("general:border_size");
    return *PBORDER;
}

}
