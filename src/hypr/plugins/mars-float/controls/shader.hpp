#pragma once
#include "../common.hpp"

#include <hyprland/src/render/Shader.hpp>

namespace mars_float::controls {

    inline constexpr int TONE_COLUMNS = 16;
    inline constexpr int TONE_ROWS    = 6;

    struct STonePass {
        SP<CShader> shader;
        GLint       frame = -1, from = -1, step = -1;
    };

    struct SCornerPass {
        SP<CShader> shader;
        GLint       tone = -1, pixels = -1, alpha = -1, marks = -1, press = -1, radius = -1, power = -1;
        GLint       count = -1, hover = -1, filled = -1;
    };

    inline STonePass   g_tonePass;
    inline SCornerPass g_cornerPass;

    bool ensureShaders();
    void destroyShaders();

}
