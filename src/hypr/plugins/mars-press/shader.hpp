// mars-press: the dent's shader, compiled on the first dent.
#pragma once

#include "common.hpp"

namespace mars_press {

    inline SP<CShader> g_shader;
    struct SLocations {
        GLint fbSize = -1, center = -1, clip = -1, amount = -1, dent = -1, radius = -1, shade = -1;
    };
    inline SLocations g_loc;
    inline bool       g_shaderFailed = false;

    bool ensureShader();

} // namespace mars_press
