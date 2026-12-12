#pragma once
#include "buttons.hpp"

#include <hyprland/src/render/Framebuffer.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>

namespace mars_float::controls {

    inline constexpr const char* CORNER_PASS_NAME = "CMarsFloatControls";

    struct STone {
        SP<Render::IFramebuffer> pixel;
    };

    struct SLook {
        CBox                   pixels;
        float                  scale  = 1;
        float                  alpha  = 1;
        float                  marks  = 1;
        float                  radius = 0;
        float                  power  = 2;
        int                    count  = 0;
        std::optional<eButton> hover;
        bool                   pressed = false;
        bool                   filled  = false;
    };

    class CCornerElement : public IPassElement {
      public:
        CCornerElement(const SLook& look, SP<STone> tone);

        std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override;
        bool                          needsLiveBlur(Render::CRenderContext& ctx) override;
        bool                          needsPrecomputeBlur(Render::CRenderContext& ctx) override;
        std::optional<CBox>           boundingBox(Render::CRenderContext& ctx) override;
        const char*                   passName() override;
        ePassElementType              type() override;

      private:
        SLook     m_look;
        SP<STone> m_tone;
    };

}
