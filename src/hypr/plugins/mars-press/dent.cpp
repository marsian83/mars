// mars-press: the pass element that bends the dent into the frame.
#include "dent.hpp"

#include "press.hpp"
#include "shader.hpp"

namespace mars_press {

    void CDentElement::drawPass(RenderCtx& ctx, const SP<ITexture>& tex, const Vector2D& fb, const CBox& scissor, double amount, double radius) {
        const bool BLEND = glIsEnabled(GL_BLEND);
        g_pHyprOpenGL->blend(false); // replace pixels, don't composite over them
        scissorTo(ctx, scissor);

        auto shader = g_pHyprOpenGL->useShader(g_shader);
        shader->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, projectToTarget(ctx, CBox{0, 0, fb.x, fb.y}).getMatrix());
        shader->setUniformInt(SHADER_TEX, 0);
        glUniform2f(g_loc.fbSize, fb.x, fb.y);
        glUniform2f(g_loc.center, m_center.x, m_center.y);
        glUniform4f(g_loc.clip, m_window.x, m_window.y, m_window.x + m_window.w, m_window.y + m_window.h);
        glUniform1f(g_loc.amount, amount);
        glUniform1f(g_loc.dent, cfg.dent->value());
        glUniform1f(g_loc.radius, radius);
        glUniform1f(g_loc.shade, cfg.shade->value());

        glActiveTexture(GL_TEXTURE0);
        tex->bind();
        glBindVertexArray(shader->getUniformLocation(SHADER_SHADER_VAO));
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glBindVertexArray(0);
        tex->unbind();

        scissorOff(ctx);
        g_pHyprOpenGL->blend(BLEND);
    }

    void CDentElement::drawDent(RenderCtx& ctx) {
        auto& rd  = renderData(ctx);
        auto  mon = rd.pMonitor.lock();
        auto  cur = rd.currentFB;
        if (!mon || !cur || !cur->getTexture() || !ensureShader())
            return;

        const double R    = std::max(1.0, (double)cfg.radius->value() * mon->m_scale);
        const CBox   DENT = CBox{m_center - Vector2D{R, R}, {2 * R, 2 * R}}.intersection(m_window).round();
        if (DENT.empty())
            return;

        // Hyprland's shared per-monitor scratch buffer: pooled and reused by
        // its own effects (blur etc.), freed by Hyprland when unused for a while.
        auto snap = mon->resources()->getUnusedWorkBuffer();
        if (!snap)
            return;

        const Vector2D FB = cur->m_size;

        // 1. snapshot the dent's box of the frame (can't read the frame while drawing into it)
        {
            auto guard = bindTempFB(ctx, snap);
            drawPass(ctx, cur->getTexture(), FB, DENT, 0.0, R);
        }
        // 2. draw it back, bent
        drawPass(ctx, snap->getTexture(), FB, DENT, m_amount, R);
    }

    void queueDent([[maybe_unused]] RenderCtx& ctx, const PHLWINDOW& w, const PHLMONITOR& m) {
        // The math assumes an unrotated output; on a rotated/flipped one the
        // dent would land in the wrong place, so leave those alone.
        if (m->m_transform != WL_OUTPUT_TRANSFORM_NORMAL)
            return;

        for (auto& p : g_presses) {
            if (p.window.lock() != w)
                continue;
            // a window can be drawn in two passes (main, then popups); dent the
            // first only, so a menu that just opened at the cursor isn't bent
            if (p.lastFrame == g_frame)
                return;
            p.lastFrame = g_frame;

            const double A = p.amount();
            if (A < 0.001)
                return;

            const CBox     BOX    = drawnBox(w);
            const CBox     WIN    = BOX.copy().translate(-m->m_position).scale(m->m_scale);
            const Vector2D CENTER = (BOX.pos() + p.rel * BOX.size() - m->m_position) * m->m_scale;

#ifdef MARS_HL057
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CDentElement>(CENTER, WIN, A));
#else
            g_pHyprRenderer->addPassElement(makeUnique<CDentElement>(CENTER, WIN, A));
#endif
            return;
        }
    }

} // namespace mars_press
