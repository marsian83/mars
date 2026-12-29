// mars_hypr: the shaders the window buttons are drawn with, compiled the first time they show.
#pragma once

#include "host.hpp"
#include "layout.hpp"

#include <hyprland/src/render/OpenGL.hpp>
#include <hyprland/src/render/Shader.hpp>

#include <format>
#include <string>
#include <utility>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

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

    inline constexpr const char* VERT = R"#(#version 300 es
uniform mat3 proj;
in vec2 pos;
in vec2 texcoord;
out vec2 v_texcoord;
void main() {
    gl_Position = vec4(proj * vec3(pos, 1.0), 1.0);
    v_texcoord = texcoord;
})#";

    inline constexpr const char* TONE_FRAG = R"#(
precision highp float;
uniform sampler2D uFrame;
uniform vec2 uFrom;
uniform vec2 uStep;
layout(location = 0) out vec4 fragColor;

void main() {
    ivec2 last = textureSize(uFrame, 0) - 1;
    float light = 0.0;
    for (int y = 0; y < SAMPLES.y; y++)
        for (int x = 0; x < SAMPLES.x; x++)
            light += dot(texelFetch(uFrame, clamp(ivec2(uFrom + (vec2(x, y) + 0.5) * uStep), ivec2(0), last), 0).rgb, vec3(0.2126, 0.7152, 0.0722));
    fragColor = vec4(step(0.5, light / float(SAMPLES.x * SAMPLES.y)));
})#";

    inline constexpr const char* CORNER_FRAG = R"#(
precision highp float;
in vec2 v_texcoord;
uniform sampler2D uTone;
uniform float uPixels;
uniform float uAlpha;
uniform float uMarks;
uniform float uPress;
uniform float uRadius;
uniform float uPower;
uniform int uCount;
uniform int uHover;
uniform bool uFilled;
layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec4 mirrorColor;

const int CLOSE = 0;
const int FILL  = 1;

const float MARK_GRID   = 0.8;
const float HALF_STROKE = 0.75;

const vec4 DUSK_SHADE = vec4(0.063, 0.035, 0.020, 0.48);
const vec4 DAWN_SHADE = vec4(1.0, 0.992, 0.980, 0.80);
const vec3 DUSK_MARK  = vec3(1.0);
const vec3 DAWN_MARK  = vec3(0.106, 0.082, 0.071);
const vec3 DUSK_PLATE = vec3(0.902, 0.855, 0.796);
const vec3 DAWN_PLATE = DAWN_MARK;
const vec3 CLOSE_PLATE = vec3(0.851, 0.349, 0.173);

float roundedBox(vec2 p, vec2 extent, float radius) {
    vec2 q = abs(p) - extent + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float line(vec2 p, vec2 end) {
    return length(p - end * clamp(dot(p, end) / dot(end, end), -1.0, 1.0));
}

float cover(float distance) {
    return clamp(0.5 - distance * uPixels, 0.0, 1.0);
}

float outwardCorners(vec2 p) {
    vec2 q = vec2(p.x, -p.y);
    q = q.x + q.y < 0.0 ? -q : q;
    q = q.y > q.x ? q.yx : q;
    return q.y > 3.2 ? abs(length(q - 3.2) - 2.8) : length(vec2(q.x - 6.0, q.y - clamp(q.y, 0.6, 3.2)));
}

float strokeOf(int button, vec2 p) {
    if (button == CLOSE)
        return min(line(p, vec2(4.6, 4.6)), line(p, vec2(4.6, -4.6)));
    if (button != FILL)
        return line(p, vec2(5.6, 0.0));
    return uFilled ? abs(roundedBox(p, vec2(3.6), 2.2)) : outwardCorners(p);
}

float mark(int button, vec2 p) {
    return cover((strokeOf(button, p / MARK_GRID) - HALF_STROKE) * MARK_GRID);
}

float insideWindow(vec2 at) {
    vec2 q = max(uRadius - at, 0.0);
    if (uRadius <= 0.0 || q.x <= 0.0 || q.y <= 0.0)
        return 1.0;
    return cover(pow(pow(q.x, uPower) + pow(q.y, uPower), 1.0 / uPower) - uRadius);
}

float grain() {
    return (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
}

vec4 over(vec4 top, vec4 under) {
    return top + under * (1.0 - top.a);
}

void main() {
    vec2 at = vec2(1.0 - v_texcoord.x, v_texcoord.y) * SIZE;
    bool dawn = texelFetch(uTone, ivec2(0), 0).r > 0.5;
    vec2 full = vec2(INSET + BUTTONS * SLOT, INSET + SLOT);
    vec2 fade = 1.0 - smoothstep(full, SIZE, at);
    vec4 shade = dawn ? DAWN_SHADE : DUSK_SHADE;
    float strength = shade.a * fade.x * fade.y;
    vec4 color = vec4(shade.rgb * strength + (strength > 0.0 ? grain() : 0.0), strength);

    vec2 pivot = vec2(INSET + SLOT * 0.5);
    vec2 m = pivot + (at - pivot) / uMarks;
    int button = int(floor((m.x - INSET) / SLOT));
    if (button >= 0 && button < uCount && abs(m.y - pivot.y) < SLOT * 0.5) {
        vec2 p = vec2(pivot.x + float(button) * SLOT - m.x, m.y - pivot.y);
        vec3 ink = dawn ? DAWN_MARK : DUSK_MARK;
        if (button == uHover) {
            p /= uPress;
            vec3 plate = button == CLOSE ? CLOSE_PLATE : dawn ? DAWN_PLATE : DUSK_PLATE;
            float filled = cover(roundedBox(p, vec2(14.0), 8.0));
            color = over(vec4(plate * filled, filled), color);
            ink = button == CLOSE || dawn ? DUSK_MARK : DAWN_MARK;
        }
        float drawn = mark(button, p);
        color = over(vec4(ink * drawn, drawn), color);
    }

    fragColor = color * uAlpha * insideWindow(at);
    mirrorColor = fragColor;
})#";

    inline std::string withSizes(const char* frag) {
        return std::format("#version 300 es\n"
                           "#define SIZE vec2({:.1f}, {:.1f})\n"
                           "#define INSET {:.1f}\n"
                           "#define SLOT {:.1f}\n"
                           "#define BUTTONS {}.0\n"
                           "#define SAMPLES ivec2({}, {})\n"
                           "{}",
                           CORNER_W, CORNER_H, INSET, SLOT, BUTTONS, TONE_COLUMNS, TONE_ROWS, frag);
    }

    inline SP<CShader> built(const char* frag) {
        auto shader = makeShared<CShader>();
        return shader->createProgram(VERT, withSizes(frag), true) ? shader : nullptr;
    }

    inline STonePass tonePass(SP<CShader> shader) {
        const auto PROGRAM = shader->program();
        const auto AT      = [&](const char* name) { return glGetUniformLocation(PROGRAM, name); };
        return {.shader = std::move(shader), .frame = AT("uFrame"), .from = AT("uFrom"), .step = AT("uStep")};
    }

    inline SCornerPass cornerPass(SP<CShader> shader) {
        const auto PROGRAM = shader->program();
        const auto AT      = [&](const char* name) { return glGetUniformLocation(PROGRAM, name); };
        return {
            .shader = std::move(shader),
            .tone   = AT("uTone"),
            .pixels = AT("uPixels"),
            .alpha  = AT("uAlpha"),
            .marks  = AT("uMarks"),
            .press  = AT("uPress"),
            .radius = AT("uRadius"),
            .power  = AT("uPower"),
            .count  = AT("uCount"),
            .hover  = AT("uHover"),
            .filled = AT("uFilled"),
        };
    }

    class CShaders {
      public:
        explicit CShaders(SP<const SHost> host) : m_host(std::move(host)) {}
        ~CShaders() {
            if (!m_corner.shader || !Render::GL::g_pHyprOpenGL)
                return;
            Render::GL::g_pHyprOpenGL->makeEGLCurrent();
            m_tone.shader->destroy();
            m_corner.shader->destroy();
        }

        CShaders(const CShaders&)            = delete;
        CShaders& operator=(const CShaders&) = delete;

        bool ready() {
            if (m_corner.shader)
                return true;
            if (m_failed)
                return false;
            Render::GL::g_pHyprOpenGL->makeEGLCurrent();
            auto tone   = built(TONE_FRAG);
            auto corner = built(CORNER_FRAG);
            if (!tone || !corner) {
                m_failed = true;
                HyprlandAPI::addNotification(m_host->handle, std::string{"["} + m_host->plugin + "] the window buttons' shader failed to compile, see the Hyprland log",
                                             CHyprColor{1.0, 0.3, 0.3, 1.0}, 5000);
                return false;
            }
            m_tone   = tonePass(std::move(tone));
            m_corner = cornerPass(std::move(corner));
            return true;
        }

        const STonePass& tone() const {
            return m_tone;
        }
        const SCornerPass& corner() const {
            return m_corner;
        }

      private:
        SP<const SHost> m_host;
        STonePass       m_tone;
        SCornerPass     m_corner;
        bool            m_failed = false;
    };

}

#pragma GCC visibility pop
