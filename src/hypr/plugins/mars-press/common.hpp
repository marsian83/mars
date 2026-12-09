// mars-press: includes, the plugin handle, the config values and the 0.56 / 0.57 helpers every part reads.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/event/EventBus.hpp>
// Hyprland 0.57 moved Window.hpp into view/window/ and dropped desktop/Workspace.hpp.
#if __has_include(<hyprland/src/desktop/view/window/Window.hpp>)
#include <hyprland/src/desktop/view/window/Window.hpp>
#else
#include <hyprland/src/desktop/view/Window.hpp>
#endif
#include <hyprland/src/desktop/state/ViewState.hpp>
#include <hyprland/src/desktop/state/ViewHitTester.hpp>
#if __has_include(<hyprland/src/desktop/Workspace.hpp>)
#include <hyprland/src/desktop/Workspace.hpp>
#endif
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/OpenGL.hpp>
#include <hyprland/src/render/Shader.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/config/values/types/FloatValue.hpp>
#include <hyprland/src/output/Monitor.hpp>

// Hyprland 0.57 passes the render state around as a CRenderContext instead of
// keeping it in the renderer (m_renderData/m_renderPass), and moved window
// offsets into presentation(). Both versions build from this file: the
// differences are kept to the small helpers below.
#if __has_include(<hyprland/src/render/Context.hpp>)
#define MARS_HL057 1
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/input/Keys.hpp>
#include <hyprland/src/state/MonitorState.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#endif

#include <linux/input-event-codes.h>
#include <chrono>
#include <cmath>
#include <vector>

namespace mars_press {

    using namespace Render;
    using Render::GL::g_pHyprOpenGL;

    using Clock = std::chrono::steady_clock;

    // ------------------------------------------------------------ 0.56 / 0.57
#ifdef MARS_HL057
    using RenderCtx = Render::CRenderContext;
    inline auto& renderData(RenderCtx& ctx) {
        return ctx.m_data;
    }
    inline void scissorTo(RenderCtx& ctx, const CBox& box) {
        g_pHyprOpenGL->scissor(ctx, box);
    }
    inline void scissorOff(RenderCtx& ctx) {
        g_pHyprOpenGL->scissor(ctx, (const pixman_box32*)nullptr);
    }
    inline Mat3x3 projectToTarget(RenderCtx& ctx, const CBox& box) {
        return g_pHyprRenderer->projectBoxToTarget(ctx, box);
    }
    inline auto bindTempFB(RenderCtx& ctx, SP<IFramebuffer> fb) {
        return g_pHyprRenderer->bindTempFB(ctx, std::move(fb));
    }
    // The renderer's own context is protected; reach it the standard way, via a
    // member pointer named from a subclass (never instantiated).
    struct SRendererAccess : Render::IHyprRenderer {
        static RenderCtx& context() {
            return (*g_pHyprRenderer).*(&SRendererAccess::m_context);
        }
    };
    inline CRenderPass& renderPass() {
        return SRendererAccess::context().m_pass;
    }
    inline bool superHeld() {
        return static_cast<bool>(g_pInputManager->getModsFromAllKBs() & Input::ModifierMask{Input::HL_MODIFIER_META});
    }
#else
    struct RenderCtx {}; // 0.56: render state is global to the renderer
    inline auto& renderData(RenderCtx&) {
        return g_pHyprRenderer->m_renderData;
    }
    inline void scissorTo(RenderCtx&, const CBox& box) {
        g_pHyprOpenGL->scissor(box);
    }
    inline void scissorOff(RenderCtx&) {
        g_pHyprOpenGL->scissor(nullptr);
    }
    inline Mat3x3 projectToTarget(RenderCtx&, const CBox& box) {
        return g_pHyprRenderer->projectBoxToTarget(box);
    }
    inline auto bindTempFB(RenderCtx&, SP<IFramebuffer> fb) {
        return g_pHyprRenderer->bindTempFB(std::move(fb));
    }
    inline CRenderPass& renderPass() {
        return g_pHyprRenderer->m_renderPass;
    }
    inline bool superHeld() {
        return g_pInputManager->getModsFromAllKBs() & HL_MODIFIER_META;
    }
#endif

    inline HANDLE PHANDLE = nullptr;

    struct SConfig {
        SP<Config::Values::CBoolValue>  enabled;
        SP<Config::Values::CBoolValue>  rightClick;
        SP<Config::Values::CBoolValue>  touch;
        SP<Config::Values::CBoolValue>  skipFullscreen;
        SP<Config::Values::CFloatValue> dent;
        SP<Config::Values::CFloatValue> radius;
        SP<Config::Values::CFloatValue> shade;
        SP<Config::Values::CFloatValue> speed;
        SP<Config::Values::CFloatValue> debugHold; // non-zero: freeze the effect at this strength
    };
    inline SConfig cfg;

} // namespace mars_press
