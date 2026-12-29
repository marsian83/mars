// mars_hypr: the buttons in one holder's corner: fading in and out, and which one is pointed at.
#pragma once

#include "paint.hpp"
#include "../spring_config.hpp"

#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/helpers/AnimatedVariable.hpp>

#include <functional>
#include <string>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    class CCorner {
      public:
        CCorner(SP<const SHost> host, SP<CShaders> shaders, SP<IHolder> holder, std::function<void()> onFaded) :
            m_host(std::move(host)), m_shaders(std::move(shaders)), m_holder(std::move(holder)), m_tone(makeShared<STone>()) {
            const std::string PREFIX = m_host->plugin;
            m_alpha.config           = springOn("windowsIn", PREFIX + "_buttons_fade", m_host->fade);
            m_marks.config           = springOn("windowsIn", PREFIX + "_buttons_unfold", m_host->unfold);
            Animation::mgr()->createAnimation(0.F, m_alpha.value, m_alpha.config, AVARDAMAGE_NONE);
            Animation::mgr()->createAnimation(SMALL_MARKS, m_marks.value, m_marks.config, AVARDAMAGE_NONE);
            for (auto* eased : {&m_alpha, &m_marks})
                eased->value->setUpdateCallback([this](auto) { m_host->guarded("fading the window buttons", [&] { damage(); }); });
            m_alpha.value->setCallbackOnEnd(
                [this, onFaded = std::move(onFaded)](auto) {
                    if (faded())
                        m_host->guarded("clearing faded window buttons", onFaded);
                },
                false);
        }

        ~CCorner() {
            for (auto* eased : {&m_alpha, &m_marks})
                eased->value->resetAllCallbacks();
            damage();
        }

        CCorner(const CCorner&)            = delete;
        CCorner& operator=(const CCorner&) = delete;

        const void* id() const {
            return m_holder->id();
        }

        bool faded() const {
            return m_alpha.value->goal() == 0 && m_alpha.value->value() < UNSEEN;
        }

        void show() {
            *m_alpha.value = 1.F;
            *m_marks.value = 1.F;
            damage();
        }

        void hide() {
            point(std::nullopt, false);
            *m_alpha.value = 0.F;
            *m_marks.value = SMALL_MARKS;
        }

        void point(std::optional<eButton> over, bool pressed) {
            if (m_over == over && m_pressed == pressed)
                return;
            m_over    = over;
            m_pressed = pressed;
            damage();
        }

        // Answers whether the corner has moved since it was last drawn.
        bool queue(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            auto face = m_holder->face();
            if (!face)
                return false;
            face->alpha *= std::clamp(m_alpha.value->value(), 0.F, 1.F);
            if (face->alpha < UNSEEN || !cornerOf(face->box).overlaps(mon->logicalBox()))
                return false;
            const SLook LOOK = {
                .pixels  = cornerOf(monitorPixels(face->box, mon), mon->m_scale),
                .scale   = sc<float>(mon->m_scale),
                .marks   = m_marks.value->value(),
                .face    = *face,
                .hover   = m_over,
                .pressed = m_pressed,
            };
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CCornerElement>(m_host, m_shaders, LOOK, m_tone));
            return std::exchange(m_drawnAt, face->box) != face->box;
        }

      private:
        static constexpr float SMALL_MARKS = 0.8F;
        static constexpr float UNSEEN      = 0.002F;

        struct SEased {
            PHLANIMVAR<float>            value;
            SP<SAnimationPropertyConfig> config;
        };

        void damage() const {
            if (!g_pHyprRenderer)
                return;
            const auto FACE = m_holder->face();
            const CBox BOX  = FACE ? FACE->box : m_drawnAt;
            if (!BOX.empty())
                g_pHyprRenderer->damageBox(cornerOf(BOX).expand(1));
        }

        SP<const SHost>        m_host;
        SP<CShaders>           m_shaders;
        SP<IHolder>            m_holder;
        SEased                 m_alpha;
        SEased                 m_marks;
        SP<STone>              m_tone;
        CBox                   m_drawnAt;
        std::optional<eButton> m_over;
        bool                   m_pressed = false;
    };

}

#pragma GCC visibility pop
