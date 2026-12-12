#pragma once
#include "common.hpp"

#include <hyprland/src/render/Context.hpp>

#include <initializer_list>

namespace mars_float {

    inline int g_elementsDrawing = 0;

    template <typename Fn>
    void drawGuarded(const char* where, Fn&& fn) {
        ++g_elementsDrawing;
        guarded(where, std::forward<Fn>(fn));
        --g_elementsDrawing;
    }

    inline bool drawsToScreen(const Render::CRenderContext& ctx) {
        return ctx.m_mode == Render::RENDER_MODE_NORMAL && !ctx.m_renderingSnapshot;
    }

    inline CBox monitorPixels(const CBox& global, const PHLMONITOR& mon) {
        return global.copy().translate(-mon->m_position).scale(mon->m_scale).round();
    }

    Vector2D drawnOffset(const PHLWINDOW& w);
    CBox     drawnBox(const PHLWINDOW& w);
    void     dropQueuedElements(std::initializer_list<const char*> names);

}
