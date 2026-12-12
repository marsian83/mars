#include "corner.hpp"
#include "../drawing.hpp"
#include "../springs.hpp"

#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>

namespace mars_float {
#include "../feels.hpp"
}

namespace mars_float::controls {

    namespace {

        constexpr float SMALL_MARKS = 0.8F;
        constexpr float UNSEEN      = 0.002F;

    }

    CCorner::CCorner(const PHLWINDOW& w, std::function<void()> onFaded) : m_window(w), m_tone(makeShared<STone>()) {
        m_alpha.config = springOn("windowsIn", "mars_float_controls_fade", mars_hypr::springOf(FEEL_FADE.response, FEEL_FADE.damping));
        m_marks.config = springOn("windowsIn", "mars_float_controls_unfold", mars_hypr::springOf(FEEL_UNFOLD.response, FEEL_UNFOLD.damping));
        Animation::mgr()->createAnimation(0.F, m_alpha.value, m_alpha.config, w, AVARDAMAGE_NONE);
        Animation::mgr()->createAnimation(SMALL_MARKS, m_marks.value, m_marks.config, w, AVARDAMAGE_NONE);
        for (auto* eased : {&m_alpha, &m_marks})
            eased->value->setUpdateCallback([this](auto) {
                if (!g_broken)
                    guarded("fading the window buttons", [&] { damage(); });
            });
        m_alpha.value->setCallbackOnEnd(
            [this, onFaded = std::move(onFaded)](auto) {
                if (!g_broken && faded())
                    guarded("clearing faded window buttons", onFaded);
            },
            false);
    }

    CCorner::~CCorner() {
        for (auto* eased : {&m_alpha, &m_marks})
            eased->value->resetAllCallbacks();
        damage();
    }

    PHLWINDOW CCorner::window() const {
        return m_window.lock();
    }

    bool CCorner::faded() const {
        return m_alpha.value->goal() == 0 && m_alpha.value->value() < UNSEEN;
    }

    void CCorner::show() {
        *m_alpha.value = 1.F;
        *m_marks.value = 1.F;
        damage();
    }

    void CCorner::hide() {
        point(std::nullopt, false);
        *m_alpha.value = 0.F;
        *m_marks.value = SMALL_MARKS;
    }

    void CCorner::point(std::optional<eButton> over, bool pressed) {
        if (m_over == over && m_pressed == pressed)
            return;
        m_over    = over;
        m_pressed = pressed;
        damage();
    }

    bool CCorner::queue(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
        const auto W = window();
        if (!W || !takesControls(W))
            return false;
        const CBox  BOX          = drawnBox(W);
        const auto  PRESENTATION = W->presentation().renderPresentation();
        const float ALPHA        = std::clamp(m_alpha.value->value(), 0.F, 1.F) * PRESENTATION.fadeAlpha;
        if (ALPHA < UNSEEN || !cornerOf(BOX).overlaps(mon->logicalBox()))
            return false;
        const SLook LOOK = {
            .pixels  = cornerOf(monitorPixels(BOX, mon), mon->m_scale),
            .scale   = sc<float>(mon->m_scale),
            .alpha   = ALPHA,
            .marks   = m_marks.value->value(),
            .radius  = W->presentation().rounding(),
            .power   = W->presentation().roundingPower(),
            .count   = buttonCount(W),
            .hover   = m_over,
            .pressed = m_pressed,
            .filled  = isFullscreen(W, Fullscreen::FSMODE_MAXIMIZED),
        };
        Render::IHyprRenderer::addPassElement(ctx, makeUnique<CCornerElement>(LOOK, m_tone));
        return std::exchange(m_drawnAt, BOX) != BOX;
    }

    void CCorner::damage() const {
        if (const auto W = window(); W && g_pHyprRenderer)
            g_pHyprRenderer->damageBox(cornerOf(drawnBox(W)).expand(1));
    }

}
