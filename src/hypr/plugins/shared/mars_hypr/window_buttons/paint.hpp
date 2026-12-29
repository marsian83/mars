// mars_hypr: drawing the window buttons of one corner: the shade under them and the marks.
#pragma once

#include "host.hpp"
#include "shader.hpp"
#include "../pass_elements.hpp"

#include <hyprland/src/render/Framebuffer.hpp>
#include <hyprland/src/render/OpenGL.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>

#include <array>
#include <vector>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    struct STone {
        SP<Render::IFramebuffer> pixel;
    };

    struct SLook {
        CBox                   pixels;
        float                  scale = 1;
        float                  marks = 1;
        SFace                  face;
        std::optional<eButton> hover;
        bool                   pressed = false;
    };

    class CCornerElement : public IPassElement {
      public:
        CCornerElement(SP<const SHost> host, SP<CShaders> shaders, const SLook& look, SP<STone> tone) :
            m_host(std::move(host)), m_shaders(std::move(shaders)), m_look(look), m_tone(std::move(tone)) {}

        std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
            whileDrawing([&] { m_host->guarded("drawing the window buttons", [&] { paint(ctx); }); });
            return {};
        }
        bool needsLiveBlur(Render::CRenderContext&) override {
            return false;
        }
        bool needsPrecomputeBlur(Render::CRenderContext&) override {
            return false;
        }
        std::optional<CBox> boundingBox(Render::CRenderContext&) override {
            return m_look.pixels.copy().scale(1 / m_look.scale).expand(1);
        }
        const char* passName() override {
            return m_host->passName;
        }
        ePassElementType type() override {
            return EK_CUSTOM;
        }

      private:
        static constexpr std::array<GLfloat, 9> WHOLE_TARGET = {2, 0, -1, 0, 2, -1, 0, 0, 1};
        static constexpr float                  PRESSED_SIZE = 0.92F;

        template <typename Draw>
        static void withQuad(const WP<CShader>& shader, Draw&& draw) {
            glBindVertexArray(shader->getUniformLocation(SHADER_SHADER_VAO));
            draw([] { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4); });
            glBindVertexArray(0);
        }

        static void bindTexture(const SP<Render::ITexture>& texture, GLint sampler) {
            Render::GL::g_pHyprOpenGL->setActiveTexture(GL_TEXTURE0);
            texture->bind();
            glUniform1i(sampler, 0);
        }

        void paint(Render::CRenderContext& ctx) {
            CBox box = m_look.pixels;
            ctx.m_data.renderModif.applyToBox(box);
            if (!m_tone->pixel && ctx.m_data.currentFB && ctx.m_data.currentFB->getTexture())
                readTone(ctx, box);
            if (m_tone->pixel)
                drawCorner(ctx, box);
        }

        void readTone(Render::CRenderContext& ctx, const CBox& corner) {
            using Render::GL::g_pHyprOpenGL;
            const auto FRAME = ctx.m_data.currentFB->getTexture();
            const auto PIXEL = g_pHyprRenderer->createFB("mars window buttons' tone");
            if (!PIXEL->alloc(1, 1))
                return;
            const Vector2D UNDER = Vector2D{INSET + BUTTONS * SLOT, INSET + SLOT} * m_look.scale;

            const auto TARGET = g_pHyprRenderer->bindTempFB(ctx, PIXEL);
            g_pHyprOpenGL->disableScissor();
            g_pHyprOpenGL->blend(false);
            const auto& PASS   = m_shaders->tone();
            const auto  SHADER = g_pHyprOpenGL->useShader(PASS.shader);
            SHADER->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, WHOLE_TARGET);
            bindTexture(FRAME, PASS.frame);
            glUniform2f(PASS.from, corner.x + corner.w - UNDER.x, corner.y);
            glUniform2f(PASS.step, UNDER.x / TONE_COLUMNS, UNDER.y / TONE_ROWS);
            withQuad(SHADER, [](auto quad) { quad(); });
            FRAME->unbind();
            m_tone->pixel = PIXEL;
        }

        void drawCorner(Render::CRenderContext& ctx, const CBox& box) {
            using Render::GL::g_pHyprOpenGL;
            const auto  TONE = m_tone->pixel->getTexture();
            const auto& PASS = m_shaders->corner();
            const auto& FACE = m_look.face;
            g_pHyprOpenGL->blend(true);
            const auto SHADER = g_pHyprOpenGL->useShader(PASS.shader);
            SHADER->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, g_pHyprRenderer->projectBoxToTarget(ctx, box).getMatrix());
            bindTexture(TONE, PASS.tone);
            glUniform1f(PASS.pixels, sc<float>(box.w / CORNER_W));
            glUniform1f(PASS.alpha, FACE.alpha);
            glUniform1f(PASS.marks, m_look.marks);
            glUniform1f(PASS.press, m_look.pressed ? PRESSED_SIZE : 1.F);
            glUniform1f(PASS.radius, FACE.radius);
            glUniform1f(PASS.power, FACE.power);
            glUniform1i(PASS.count, FACE.buttons);
            glUniform1i(PASS.hover, m_look.hover ? sc<int>(*m_look.hover) : -1);
            glUniform1i(PASS.filled, FACE.filled);

            CRegion visible = ctx.m_data.damage.copy().intersect(box);
            if (!ctx.m_data.clipBox.empty())
                visible.intersect(ctx.m_data.clipBox);
            withQuad(SHADER, [&](auto quad) {
                visible.forEachRect([&](const auto& RECT) {
                    g_pHyprOpenGL->scissor(ctx, &RECT, ctx.m_data.transformDamage);
                    quad();
                });
            });
            g_pHyprOpenGL->disableScissor();
            TONE->unbind();
        }

        SP<const SHost> m_host;
        SP<CShaders>    m_shaders;
        SLook           m_look;
        SP<STone>       m_tone;
    };

}

#pragma GCC visibility pop
