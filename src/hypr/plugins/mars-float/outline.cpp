#include "outline.hpp"
#include "drawing.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/spring_curve.hpp"

#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/render/OpenGL.hpp>
#include <hyprland/src/render/Shader.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>
#include <hyprland/src/render/pass/RectPassElement.hpp>
#include <hyprland/src/render/pass/TexPassElement.hpp>

#include <hyprutils/animation/Spring.hpp>

#include <array>
#include <chrono>

namespace mars_float {
#include "feels.hpp"
}

namespace mars_float::outline {

    namespace {

        using Clock = std::chrono::steady_clock;

        constexpr const char* PASS_NAME = "CMarsFloatOutline";

        constexpr float  RIM_PX        = 3;
        constexpr float  GLOW_PX       = 16;
        constexpr double SETTLED_PX    = 0.25;
        constexpr double SETTLED_SPEED = 4;
        constexpr double UNSEEN        = 0.004;
        constexpr double SAME_AXIS_PX  = 8;

        constexpr double NAME_PX      = 14;
        constexpr int    NAME_WEIGHT  = 500;
        constexpr double NAME_ROOM_PX = 280;
        constexpr double NAME_PAD_X   = 14;
        constexpr double NAME_PAD_Y   = 8;
        constexpr double NAME_PLATE_A = 0.86;

        constexpr const char* VERT = R"#(#version 300 es
uniform mat3 proj;
in vec2 pos;
in vec2 texcoord;
out vec2 v_texcoord;
void main() {
    gl_Position = vec4(proj * vec3(pos, 1.0), 1.0);
    v_texcoord = texcoord;
})#";

        constexpr const char* FRAG = R"#(#version 300 es
precision highp float;
in vec2 v_texcoord;
uniform vec2 uSize;
uniform float uRadius;
uniform float uPower;
uniform float uRim;
uniform float uGlow;
uniform float uAlpha;
uniform vec3 uColor;
layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec4 mirrorColor;

const vec2 LIGHT = vec2(0.447, -0.894);

// xy: which way is out, z: how far outside the edge
vec3 edge(vec2 p) {
    float r = min(uRadius, min(uSize.x, uSize.y) * 0.5);
    vec2 q = abs(p) - uSize * 0.5 + r;
    vec2 s = vec2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
    if (q.x <= 0.0 || q.y <= 0.0 || r <= 0.0)
        return q.x > q.y ? vec3(s.x, 0.0, q.x - r) : vec3(0.0, s.y, q.y - r);
    float n = pow(pow(q.x, uPower) + pow(q.y, uPower), 1.0 / uPower);
    vec2 g = pow(q / n, vec2(uPower - 1.0));
    return vec3(normalize(g) * s, (n - r) / length(g));
}

void main() {
    vec3 e = edge((v_texcoord - 0.5) * uSize);
    float inside = clamp(0.5 - e.z, 0.0, 1.0);
    float rim = inside * clamp(e.z + uRim + 0.5, 0.0, 1.0);
    float lit = 0.5 + 0.5 * dot(e.xy, LIGHT);
    float fill = inside * (0.17 + 0.22 * exp(min(e.z, 0.0) / uGlow));
    float alpha = max(rim * 0.95, fill);
    vec3 color = mix(uColor, mix(uColor, vec3(1.0), lit * lit * 0.6), rim);
    fragColor = vec4(color * alpha, alpha) * uAlpha;
    mirrorColor = fragColor;
})#";

        struct SShader {
            SP<CShader> shader;
            GLint       size = -1, radius = -1, power = -1, rim = -1, glow = -1, alpha = -1, color = -1;
        };

        // A new goal, or another feel, keeps the place and the speed.
        struct SEase {
            double at    = 0;
            double goal  = 0;
            double speed = 0;
            SFeel  feel  = FEEL_LEAP;

            void   step(double seconds) {
                const auto CURVE = mars_hypr::springCurve(mars_hypr::springOf(feel.response, feel.damping), 1);
                float      value = sc<float>(1 + at - goal);
                float      pace  = sc<float>(speed);
                Hyprutils::Animation::advanceSpring(value, pace, CURVE, std::chrono::duration<float>(seconds));
                at    = goal + value - 1;
                speed = pace;
            }

            void warp() {
                at    = goal;
                speed = 0;
            }
        };

        struct SName {
            std::string          text;
            std::string          drawnText;
            Config::INTEGER      ink = 0;
            double               scale = 0;
            SP<Render::ITexture> texture;
        };

        struct SOutline {
            SPlace               place;
            std::array<SEase, 4> sides;
            SEase                alpha;
            SName                name;
            CBox                 drawn;

            CBox                 box() const {
                return {sides[0].at, sides[1].at, std::max(sides[2].at - sides[0].at, 1.0), std::max(sides[3].at - sides[1].at, 1.0)};
            }

            // Where it is drawn and where it goes: it can start and end off its screen, where nothing asks for a frame.
            CBox way() const {
                const CBox   FROM = drawn.empty() ? box() : drawn;
                const double X = std::min(FROM.x, sides[0].goal), Y = std::min(FROM.y, sides[1].goal);
                return {X, Y, std::max(FROM.x + FROM.w, sides[2].goal) - X, std::max(FROM.y + FROM.h, sides[3].goal) - Y};
            }

            bool resting() const {
                return std::ranges::all_of(sides, [](const SEase& s) { return s.at == s.goal; }) && alpha.at == alpha.goal;
            }

            bool gone() const {
                return alpha.goal == 0 && alpha.at == 0;
            }
        };

        struct SDrawing {
            std::array<SOutline, 2> outlines;
            PHLWINDOWREF            under;
            SShader                 shader;
            CHyprSignalListener     framePre;
            CHyprSignalListener     frameStage;
            SP<CEventLoopTimer>     sweep;
            Clock::time_point       stepped;
        };

        SDrawing g_drawing;

        SOutline& of(eWhich which) {
            return g_drawing.outlines[sc<size_t>(which)];
        }

        std::array<double, 4> sidesOf(const CBox& box) {
            return {box.x, box.y, box.x + box.w, box.y + box.h};
        }

        bool still() {
            static auto PENABLED = CConfigValue<Config::INTEGER>("animations:enabled");
            return !*PENABLED || mars_hypr::reducedMotion();
        }

        CHyprColor colorOf(const SP<Config::Values::CColorValue>& chosen) {
            return CHyprColor{sc<uint64_t>(chosen->value())};
        }

        const SShader& shader() {
            auto& made = g_drawing.shader;
            if (made.shader)
                return made;
            auto program = makeShared<CShader>();
            if (!program->createProgram(VERT, FRAG, true))
                throw std::runtime_error("the outline's shader did not compile");
            const auto AT = [&](const char* name) { return glGetUniformLocation(program->program(), name); };
            made          = {.shader = program,
                             .size   = AT("uSize"),
                             .radius = AT("uRadius"),
                             .power  = AT("uPower"),
                             .rim    = AT("uRim"),
                             .glow   = AT("uGlow"),
                             .alpha  = AT("uAlpha"),
                             .color  = AT("uColor")};
            return made;
        }

        struct SLook {
            CBox       pixels;
            float      scale  = 1;
            float      radius = 0;
            float      power  = 2;
            float      alpha  = 1;
            CHyprColor color;
        };

        class COutlineElement : public IPassElement {
          public:
            explicit COutlineElement(const SLook& look) : m_look(look) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("drawing the outline", [&] { paint(ctx); });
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
                return PASS_NAME;
            }
            ePassElementType type() override {
                return EK_CUSTOM;
            }

          private:
            SLook m_look;

            void  paint(Render::CRenderContext& ctx) {
                using Render::GL::g_pHyprOpenGL;
                const CBox& box = m_look.pixels;
                const auto& PASS = shader();
                g_pHyprOpenGL->blend(true);
                const auto SHADER = g_pHyprOpenGL->useShader(PASS.shader);
                SHADER->setUniformMatrix3fv(SHADER_PROJ, 1, GL_TRUE, g_pHyprRenderer->projectBoxToTarget(ctx, box).getMatrix());
                glUniform2f(PASS.size, box.w, box.h);
                glUniform1f(PASS.radius, m_look.radius * m_look.scale);
                glUniform1f(PASS.power, m_look.power);
                glUniform1f(PASS.rim, RIM_PX * m_look.scale);
                glUniform1f(PASS.glow, GLOW_PX * m_look.scale);
                glUniform1f(PASS.alpha, m_look.alpha);
                glUniform3f(PASS.color, m_look.color.r, m_look.color.g, m_look.color.b);

                CRegion visible = ctx.m_data.damage.copy().intersect(box);
                if (!ctx.m_data.clipBox.empty())
                    visible.intersect(ctx.m_data.clipBox);
                glBindVertexArray(SHADER->getUniformLocation(SHADER_SHADER_VAO));
                visible.forEachRect([&](const auto& RECT) {
                    g_pHyprOpenGL->scissor(ctx, &RECT, ctx.m_data.transformDamage);
                    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                });
                glBindVertexArray(0);
                g_pHyprOpenGL->disableScissor();
            }
        };

        void damage(const SOutline& o, const CBox& box, const PHLMONITOR& rendering) {
            const auto MONITOR = o.place.monitor.lock();
            if (!MONITOR || !MONITOR->m_enabled || box.empty())
                return;
            const CBox LOCAL = mars_hypr::monitorPixels(box, MONITOR).expand(2);
            if (MONITOR == rendering)
                MONITOR->m_damage.damage(LOCAL);
            else
                MONITOR->addDamage(LOCAL);
        }

        void stepOne(SOutline& o, double seconds) {
            const bool STILL = still();
            for (auto& side : o.sides) {
                side.step(seconds);
                if (STILL || (std::abs(side.at - side.goal) < SETTLED_PX && std::abs(side.speed) < SETTLED_SPEED))
                    side.warp();
            }
            o.alpha.step(seconds);
            if (std::abs(o.alpha.at - o.alpha.goal) < UNSEEN)
                o.alpha.warp();
        }

        bool allGone() {
            return std::ranges::all_of(g_drawing.outlines, &SOutline::gone);
        }

        void onFrameStart(const PHLMONITOR& rendering) {
            const auto   NOW     = Clock::now();
            const double SECONDS = std::chrono::duration<double>(NOW - std::exchange(g_drawing.stepped, NOW)).count();
            for (auto& o : g_drawing.outlines) {
                if (o.resting())
                    continue;
                stepOne(o, SECONDS);
                damage(o, o.drawn, rendering);
                o.drawn = o.box();
                damage(o, o.drawn, rendering);
            }
            if (allGone() && g_drawing.sweep)
                g_drawing.sweep->updateTimeout(std::chrono::milliseconds(0));
        }

        void queueName(SOutline& o, Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            auto&        name  = o.name;
            const double SCALE = mon->m_scale;
            if (name.text.empty())
                return;
            const auto INK_COLOR = cfg.fg->value();
            if (!name.texture || name.drawnText != name.text || name.scale != SCALE || name.ink != INK_COLOR) {
                static auto PFONT = CConfigValue<Config::STRING>("misc:font_family");
                name.texture      = g_pHyprRenderer->renderText(name.text, colorOf(cfg.fg), sc<int>(std::round(NAME_PX * SCALE)), false, *PFONT, sc<int>(NAME_ROOM_PX * SCALE), NAME_WEIGHT);
                name.drawnText    = name.text;
                name.scale        = SCALE;
                name.ink          = INK_COLOR;
            }
            if (!name.texture)
                return;
            const Vector2D PAD    = Vector2D{NAME_PAD_X, NAME_PAD_Y} * SCALE;
            const Vector2D TEXT   = name.texture->m_size;
            const CBox     WITHIN = mars_hypr::monitorPixels(o.drawn, mon);
            const CBox     INK    = CBox{WITHIN.middle() - TEXT / 2, TEXT}.round();

            CRectPassElement::SRectData plate;
            plate.box     = CBox{INK.pos() - PAD, INK.size() + PAD * 2};
            plate.clipBox = WITHIN;
            plate.color   = colorOf(cfg.bg).modifyA(sc<float>(NAME_PLATE_A * o.alpha.at));
            plate.round   = sc<int>(plate.box.h / 2);
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CRectPassElement>(plate));

            CTexPassElement::SRenderData text;
            text.tex     = name.texture;
            text.box     = INK;
            text.clipBox = WITHIN;
            text.a       = sc<float>(o.alpha.at);
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CTexPassElement>(std::move(text)));
        }

        void queue(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            for (auto& o : g_drawing.outlines) {
                if (o.gone() || o.alpha.at <= 0 || o.place.monitor.lock() != mon || o.drawn.empty())
                    continue;
                Render::IHyprRenderer::addPassElement(ctx,
                                                      makeUnique<COutlineElement>(SLook{
                                                          .pixels = mars_hypr::monitorPixels(o.drawn, mon),
                                                          .scale  = sc<float>(mon->m_scale),
                                                          .radius = o.place.radius,
                                                          .power  = o.place.power,
                                                          .alpha  = sc<float>(std::clamp(o.alpha.at, 0.0, 1.0)),
                                                          .color  = colorOf(cfg.accent),
                                                      }));
                queueName(o, ctx, mon);
            }
        }

        void onStage(const Event::SRenderStageEvent& e) {
            if (!e.monitor)
                return;
            const auto UNDER = g_drawing.under.lock();
            if (e.context && mars_hypr::drawsToScreen(e.context->get())) {
                auto& ctx = e.context->get();
                if (UNDER ? e.stage == RENDER_PRE_WINDOW && ctx.m_data.currentWindow.lock() == UNDER : e.stage == RENDER_POST_WINDOWS)
                    queue(ctx, e.monitor);
            }
            if (e.stage == RENDER_POST)
                for (const auto& o : g_drawing.outlines)
                    if (!o.resting())
                        damage(o, o.way(), nullptr);
        }

        void stopListening() {
            g_drawing.framePre.reset();
            g_drawing.frameStage.reset();
            for (auto& o : g_drawing.outlines)
                o = {};
        }

        void listen() {
            if (!g_drawing.sweep) {
                g_drawing.sweep = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
                    if (allGone())
                        stopListening();
                }, nullptr);
                g_pEventLoopManager->addTimer(g_drawing.sweep);
            }
            if (g_drawing.framePre)
                return;
            g_drawing.stepped  = Clock::now();
            g_drawing.framePre = Event::bus()->m_events.render.pre.listen([](PHLMONITOR mon) {
                if (!g_broken)
                    guarded("moving the outline", [&] { onFrameStart(mon); });
            });
            g_drawing.frameStage = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
                if (!g_broken)
                    guarded("placing the outline", [&] { onStage(e); });
            });
        }

        void wakeClock() {
            if (std::ranges::all_of(g_drawing.outlines, &SOutline::resting))
                g_drawing.stepped = Clock::now();
            listen();
        }

        // The edges it moves toward go ahead of the ones behind them: it stretches a little, then gathers.
        void aim(SOutline& o, const CBox& box) {
            const auto                  GOALS = sidesOf(box);
            const std::array<double, 2> SHIFT = {GOALS[0] + GOALS[2] - o.sides[0].at - o.sides[2].at, GOALS[1] + GOALS[3] - o.sides[1].at - o.sides[3].at};
            for (size_t i = 0; i < GOALS.size(); ++i) {
                const double ALONG  = SHIFT[i % 2];
                const bool   BEHIND = std::abs(ALONG) >= SAME_AXIS_PX && (ALONG > 0) != (i > 1);
                o.sides[i].goal     = GOALS[i];
                o.sides[i].feel     = BEHIND ? FEEL_GATHER : FEEL_LEAP;
            }
        }

    }

    SPlace placeLike(const PHLWINDOW& w, const PHLMONITOR& monitor, const CBox& box) {
        return {.monitor = monitor, .box = box, .radius = w->presentation().rounding() + sc<float>(w->getFullWindowReservedArea().topLeft.x), .power = w->presentation().roundingPower()};
    }

    // As a window with nothing set for it alone.
    SPlace placeOn(const PHLMONITOR& monitor, const CBox& box) {
        static auto PROUNDING = CConfigValue<Config::INTEGER>("decoration:rounding");
        static auto PPOWER    = CConfigValue<Config::FLOAT>("decoration:rounding_power");
        static auto PBORDER   = CConfigValue<Config::INTEGER>("general:border_size");
        return {.monitor = monitor, .box = box, .radius = sc<float>(*PROUNDING + *PBORDER), .power = *PPOWER};
    }

    bool shown(eWhich which) {
        return of(which).alpha.goal > 0;
    }

    void startFrom(eWhich which, const SPlace& place) {
        auto& o = of(which);
        damage(o, o.drawn, nullptr);
        o.place          = place;
        const auto SIDES = sidesOf(place.box);
        for (size_t i = 0; i < SIDES.size(); ++i)
            o.sides[i] = {.at = SIDES[i], .goal = SIDES[i]};
        o.alpha = {.feel = FEEL_FADE};
        o.name  = {};
    }

    void moveTo(eWhich which, const SPlace& place) {
        auto& o = of(which);
        if (o.place.monitor != place.monitor)
            startFrom(which, place);
        wakeClock();
        aim(o, place.box);
        o.place      = place;
        o.alpha.goal = 1;
        damage(o, o.way(), nullptr);
    }

    void name(eWhich which, const std::string& text) {
        auto& o = of(which);
        if (o.name.text == text)
            return;
        o.name.text = text;
        damage(o, o.drawn, nullptr);
    }

    void hide(eWhich which) {
        auto& o = of(which);
        if (o.alpha.goal == 0)
            return;
        wakeClock();
        o.alpha.goal = 0;
        damage(o, o.way(), nullptr);
    }

    void hideAll() {
        hide(eWhich::WINDOW);
        hide(eWhich::NEIGHBOUR);
    }

    void drawUnder(const PHLWINDOW& w) {
        g_drawing.under = w;
    }

    void stop() {
        for (const auto& o : g_drawing.outlines)
            damage(o, o.drawn, nullptr);
        stopListening();
        g_drawing.under.reset();
        if (g_drawing.sweep)
            g_pEventLoopManager->removeTimer(g_drawing.sweep);
        g_drawing.sweep.reset();
        g_drawing.shader = {};
        mars_hypr::dropQueuedElements({PASS_NAME});
    }

}
