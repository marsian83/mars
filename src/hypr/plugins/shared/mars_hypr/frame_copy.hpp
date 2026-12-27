// mars_hypr: a copy of the frame as it stands while it is being drawn, for a plugin that draws the screen again as a picture.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/Framebuffer.hpp>
#include <hyprland/src/render/OpenGL.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/gl/GLFramebuffer.hpp>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    // Whether this frame can be copied. `copy` is made on the first call and follows the frame's size and format from then on.
    inline bool readyToCopy(Render::CRenderContext& ctx, SP<Render::IFramebuffer>& copy, const char* name) {
        auto* source = dynamic_cast<Render::GL::CGLFramebuffer*>(ctx.m_data.currentFB.get());
        if (!source || !source->getTexture() || source->m_size.x < 1 || source->m_size.y < 1)
            return false;
        if (!copy)
            copy = g_pHyprRenderer->createFB(name);
        if (!copy->alloc(source->m_size.x, source->m_size.y, source->m_drmFormat))
            return false;
        auto* target = dynamic_cast<Render::GL::CGLFramebuffer*>(copy.get());
        return target && target->getTexture();
    }

    inline bool copyFrame(Render::CRenderContext& ctx, SP<Render::IFramebuffer>& copy, const char* name) {
        if (!readyToCopy(ctx, copy, name))
            return false;
        auto* source = dynamic_cast<Render::GL::CGLFramebuffer*>(ctx.m_data.currentFB.get());
        auto* target = dynamic_cast<Render::GL::CGLFramebuffer*>(copy.get());
        target->setImageDescription(source->imageDescription());

        const auto  BACKEND = g_pHyprRenderer->glBackend();
        const GLint W = sc<GLint>(source->m_size.x), H = sc<GLint>(source->m_size.y);
        Render::GL::CFramebufferBindingGuard bindings{BACKEND};
        BACKEND->disableScissor();
        BACKEND->bindFramebuffer(GL_READ_FRAMEBUFFER, source->getFBID());
        BACKEND->bindFramebuffer(GL_DRAW_FRAMEBUFFER, target->getFBID());
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        return true;
    }

}

#pragma GCC visibility pop
