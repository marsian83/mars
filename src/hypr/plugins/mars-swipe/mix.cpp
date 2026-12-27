// Draws one workspace mixed into the finished picture of another. What it needs from Hyprland: CONTEXT.md.
#include "mix.hpp"

#ifdef MIX_CHECKED

#include "mars_hypr/frame_copy.hpp"
#include "mars_hypr/reach.hpp"

#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/errorOverlay/Overlay.hpp>
#include <hyprland/src/notification/NotificationOverlay.hpp>
#include <hyprland/src/pointer/PointerManager.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>
#include <hyprland/src/render/pass/TexPassElement.hpp>
#include <hyprland/src/render/scene/SceneSelection.hpp>

#include <functional>

namespace mars_swipe {

using Render::IHyprRenderer;

using SDrawWorkspace = mars_hypr::SPrivate<struct DrawWorkspace, void (IHyprRenderer::*)(Render::CRenderContext&, PHLWORKSPACE, const Time::steady_tp&, Render::eSceneMode)>;
using SDrawShell     = mars_hypr::SPrivate<struct DrawShell, void (IHyprRenderer::*)(Render::CRenderContext&, PHLMONITOR, PHLWORKSPACE, const Time::steady_tp&, const Vector2D&, const float&)>;
using SDrawWindow    = mars_hypr::SPrivate<struct DrawWindow, void (IHyprRenderer::*)(Render::CRenderContext&, PHLWINDOW, PHLMONITOR, const Render::SWindowRenderPresentation&, const Time::steady_tp&,
                                                                                  bool, Render::eRenderPassMode, bool, bool)>;

}

template struct mars_hypr::SReach<mars_swipe::SDrawWorkspace, &Render::IHyprRenderer::renderWorkspace>;
template struct mars_hypr::SReach<mars_swipe::SDrawShell, &Render::IHyprRenderer::renderAllClientsForWorkspace>;
template struct mars_hypr::SReach<mars_swipe::SDrawWindow, &Render::IHyprRenderer::renderWindow>;

namespace mars_swipe {

namespace {

    constexpr const char* PICTURE = "mars-swipe picture";

    class CStep : public IPassElement {
      public:
        using Draw = std::function<std::vector<UP<IPassElement>>(Render::CRenderContext&)>;

        CStep(CBox monitor, Draw draw) : m_monitor(monitor), m_draw(std::move(draw)) {}

        std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
            return m_draw(ctx);
        }
        bool needsLiveBlur(Render::CRenderContext&) override {
            return false;
        }
        bool needsPrecomputeBlur(Render::CRenderContext&) override {
            return false;
        }
        bool undiscardable(Render::CRenderContext&) override {
            return true;
        }
        // Without this Hyprland leaves out what the second workspace covers, and the first one's picture has holes.
        bool disableSimplification(Render::CRenderContext&) override {
            return true;
        }
        bool requiresFullDamage(Render::CRenderContext&) override {
            return true;
        }
        std::optional<CBox> boundingBox(Render::CRenderContext&) override {
            return m_monitor;
        }
        const char* passName() override {
            return "mars_swipe::CStep";
        }
        ePassElementType type() override {
            return EK_CUSTOM;
        }

      private:
        CBox m_monitor;
        Draw m_draw;
    };

    void drawWhole(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& ws, const Time::steady_tp& now) {
        auto& renderer = *g_pHyprRenderer;
        if (ws) {
            (renderer.*reach(SDrawWorkspace{}))(ctx, ws, now, Render::eSceneMode::WORKSPACE_WITH_SHELL);
            return;
        }
        (renderer.*reach(SDrawShell{}))(ctx, mon, nullptr, now, Vector2D{}, 1.F);
        for (const auto& w : Desktop::windowState()->windows()) {
            if (w->mapped() && w->isFloating() && (w->m_state & Desktop::View::WINDOW_STATE_PINNED) && w->m_monitor == mon)
                (renderer.*reach(SDrawWindow{}))(ctx, w, mon, w->presentation().renderPresentation(), now, true, Render::RENDER_PASS_ALL, false, false);
        }
    }

    void drawOnTop(Render::CRenderContext& ctx, const PHLMONITOR& mon, const Time::steady_tp& now) {
        if (mon == Desktop::focusState()->monitor()) {
            Notification::overlay()->draw(ctx, mon);
            ErrorOverlay::overlay()->draw(ctx);
        }
        if (g_pHyprRenderer->shouldRenderCursor())
            Pointer::mgr()->renderSoftwareCursorsFor(ctx, mon, now, ctx.m_data.damage);
    }

}

bool mixes() {
    return true;
}

bool drawMix(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& other, double shown, SP<Render::IFramebuffer>& picture) {
    if (!mars_hypr::readyToCopy(ctx, picture, PICTURE))
        return false;
    const auto NOW = Time::steadyNow();
    const CBox ALL{{}, mon->m_size};

    IHyprRenderer::addPassElement(ctx, makeUnique<CStep>(ALL, [copy = picture](Render::CRenderContext& c) mutable {
        mars_hypr::copyFrame(c, copy, PICTURE);
        return std::vector<UP<IPassElement>>{};
    }));
    drawWhole(ctx, mon, other, NOW);

    CTexPassElement::SRenderData first;
    first.box = {{}, mon->m_transformedSize};
    first.a   = sc<float>(1.0 - shown);
    IHyprRenderer::addPassElement(ctx, makeUnique<CStep>(ALL, [first, copy = picture](Render::CRenderContext&) mutable {
        first.tex = copy->getTexture();
        std::vector<UP<IPassElement>> out;
        out.emplace_back(makeUnique<CTexPassElement>(first));
        return out;
    }));
    drawOnTop(ctx, mon, NOW);
    return true;
}

}

#else

namespace mars_swipe {

bool mixes() {
    return false;
}

bool drawMix(Render::CRenderContext&, const PHLMONITOR&, const PHLWORKSPACE&, double, SP<Render::IFramebuffer>&) {
    return false;
}

}

#endif
