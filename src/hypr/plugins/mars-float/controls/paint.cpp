#include "paint.hpp"
#include "shader.hpp"
#include "../drawing.hpp"

#include <hyprland/src/render/OpenGL.hpp>

#include <array>

namespace mars_float::controls {

    namespace {

        using Render::GL::g_pHyprOpenGL;

        constexpr std::array<GLfloat, 9> WHOLE_TARGET = {2, 0, -1, 0, 2, -1, 0, 0, 1};
        constexpr float                  PRESSED_SIZE = 0.92F;

        template <typename Draw>
        void withQuad(const WP<CShader>& shader, Draw&& draw) {
            glBindVertexArray(shader->getUniformLocation(SHADER_SHADER_VAO));
            draw([] { glDrawArrays(GL_TRIANGLE_STRIP, 0, 4); });
            glBindVertexArray(0);
        }

        void bindTexture(const SP<Render::ITexture>& texture, GLint sampler) {
            g_pHyprOpenGL->setActiveTexture(GL_TEXTURE0);
            texture->bind();
            glUniform1i(sampler, 0);
        }

        void readTone(Render::CRenderContext& ctx, STone& tone, const CBox& corner, float scale) {
            const auto FRAME = ctx.m_data.currentFB->getTexture();
            const auto PIXEL = g_pHyprRenderer->createFB("mars-float tone");
            if (!PIXEL->alloc(1, 1))
                return;
            const Vector2D UNDER = Vector2D{INSET + BUTTONS * SLOT, INSET + SLOT} * scale;

            const auto TARGET = g_pHyprRenderer->bindTempFB(ctx, PIXEL);
            g_pHyprOpenGL->disableScissor();
            g_pHyprOpenGL->blend(false);
            const auto SHADER = g_pHyprOpenGL->useShader(g_tonePass.shader);
            SHADER->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, WHOLE_TARGET);
            bindTexture(FRAME, g_tonePass.frame);
            glUniform2f(g_tonePass.from, corner.x + corner.w - UNDER.x, corner.y);
            glUniform2f(g_tonePass.step, UNDER.x / TONE_COLUMNS, UNDER.y / TONE_ROWS);
            withQuad(SHADER, [](auto quad) { quad(); });
            FRAME->unbind();
            tone.pixel = PIXEL;
        }

        void drawCorner(Render::CRenderContext& ctx, const SLook& look, const SP<Render::ITexture>& tone, const CBox& box) {
            g_pHyprOpenGL->blend(true);
            const auto SHADER = g_pHyprOpenGL->useShader(g_cornerPass.shader);
            SHADER->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, g_pHyprRenderer->projectBoxToTarget(ctx, box).getMatrix());
            bindTexture(tone, g_cornerPass.tone);
            glUniform1f(g_cornerPass.pixels, sc<float>(box.w / CORNER_W));
            glUniform1f(g_cornerPass.alpha, look.alpha);
            glUniform1f(g_cornerPass.marks, look.marks);
            glUniform1f(g_cornerPass.press, look.pressed ? PRESSED_SIZE : 1.F);
            glUniform1f(g_cornerPass.radius, look.radius);
            glUniform1f(g_cornerPass.power, look.power);
            glUniform1i(g_cornerPass.count, look.count);
            glUniform1i(g_cornerPass.hover, look.hover ? sc<int>(*look.hover) : -1);
            glUniform1i(g_cornerPass.filled, look.filled);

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
            tone->unbind();
        }

    }

    CCornerElement::CCornerElement(const SLook& look, SP<STone> tone) : m_look(look), m_tone(std::move(tone)) {}

    std::vector<UP<IPassElement>> CCornerElement::draw(Render::CRenderContext& ctx) {
        drawGuarded("drawing the window controls", [&] {
            CBox box = m_look.pixels;
            ctx.m_data.renderModif.applyToBox(box);
            if (!m_tone->pixel && ctx.m_data.currentFB && ctx.m_data.currentFB->getTexture())
                readTone(ctx, *m_tone, box, m_look.scale);
            if (m_tone->pixel)
                drawCorner(ctx, m_look, m_tone->pixel->getTexture(), box);
        });
        return {};
    }

    bool CCornerElement::needsLiveBlur(Render::CRenderContext&) {
        return false;
    }

    bool CCornerElement::needsPrecomputeBlur(Render::CRenderContext&) {
        return false;
    }

    std::optional<CBox> CCornerElement::boundingBox(Render::CRenderContext&) {
        return m_look.pixels.copy().scale(1 / m_look.scale).expand(1);
    }

    const char* CCornerElement::passName() {
        return CORNER_PASS_NAME;
    }

    ePassElementType CCornerElement::type() {
        return EK_CUSTOM;
    }

}
