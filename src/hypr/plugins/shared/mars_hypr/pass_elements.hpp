// mars_hypr: a plugin's own elements in a render pass: whether they belong in it, where they go, and taking them back out before the plugin unloads.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/Renderer.hpp>

#include <initializer_list>
#include <utility>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline int g_elementsDrawing = 0;

    // An element's draw() goes through here, so nobody frees the pass it is being drawn from.
    template <typename Fn>
    void whileDrawing(Fn&& fn) {
        ++g_elementsDrawing;
        std::forward<Fn>(fn)();
        --g_elementsDrawing;
    }

    inline bool drawsToScreen(const Render::CRenderContext& ctx) {
        return ctx.m_mode == Render::RENDER_MODE_NORMAL && !ctx.m_renderingSnapshot;
    }

    inline CBox monitorPixels(const CBox& global, const PHLMONITOR& mon) {
        return global.copy().translate(-mon->m_position).scale(mon->m_scale).round();
    }

    inline void dropQueuedElements(std::initializer_list<const char*> names) {
        if (!g_pHyprRenderer || g_elementsDrawing > 0)
            return;
        auto& ctx = g_pHyprRenderer->context();
        for (const char* name : names) {
            ctx.m_pass.removeAllOfType(name);
            if (ctx.m_currentPass)
                ctx.m_currentPass->removeAllOfType(name);
        }
    }

}

#pragma GCC visibility pop
