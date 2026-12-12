#pragma once
#include "buttons.hpp"
#include "paint.hpp"

#include <hyprland/src/helpers/AnimatedVariable.hpp>
#include <hyprutils/animation/AnimationConfig.hpp>

#include <functional>

namespace mars_float::controls {

    class CCorner {
      public:
        CCorner(const PHLWINDOW& w, std::function<void()> onFaded);
        ~CCorner();

        CCorner(const CCorner&)            = delete;
        CCorner& operator=(const CCorner&) = delete;

        PHLWINDOW window() const;
        bool      faded() const;
        void      show();
        void      hide();
        void      point(std::optional<eButton> over, bool pressed);
        bool      queue(Render::CRenderContext& ctx, const PHLMONITOR& mon);

      private:
        struct SEased {
            PHLANIMVAR<float>                                   value;
            SP<Hyprutils::Animation::SAnimationPropertyConfig> config;
        };

        void                   damage() const;

        PHLWINDOWREF           m_window;
        SEased                 m_alpha;
        SEased                 m_marks;
        SP<STone>              m_tone;
        CBox                   m_drawnAt;
        std::optional<eButton> m_over;
        bool                   m_pressed = false;
    };

}
