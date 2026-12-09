// mars-press: the pass element that bends the dent into the frame.
#pragma once

#include "common.hpp"

namespace mars_press {

    constexpr const char* DENT_PASS_NAME = "CMarsPressDent";

    class CDentElement : public IPassElement {
      public:
        CDentElement(const Vector2D& center, const CBox& window, double amount) : m_center(center), m_window(window), m_amount(amount) {}

#ifdef MARS_HL057
        std::vector<UP<IPassElement>> draw(RenderCtx& ctx) override {
            drawDent(ctx);
            return {};
        }
        bool needsLiveBlur(RenderCtx&) override {
            return false;
        }
        bool needsPrecomputeBlur(RenderCtx&) override {
            return false;
        }
#else
        std::vector<UP<IPassElement>> draw() override {
            RenderCtx ctx;
            drawDent(ctx);
            return {};
        }
        bool needsLiveBlur() override {
            return false;
        }
        bool needsPrecomputeBlur() override {
            return false;
        }
#endif
        const char* passName() override {
            return DENT_PASS_NAME;
        }
        ePassElementType type() override {
            return EK_CUSTOM;
        }

      private:
        Vector2D m_center; // px in the frame
        CBox     m_window; // px in the frame
        double   m_amount;


        void drawPass(RenderCtx& ctx, const SP<ITexture>& tex, const Vector2D& fb, const CBox& scissor, double amount, double radius);
        void drawDent(RenderCtx& ctx);
    };

    // adds the dent of `w`'s press to this frame's pass, if it has one going
    void queueDent([[maybe_unused]] RenderCtx& ctx, const PHLWINDOW& w, const PHLMONITOR& m);

} // namespace mars_press
