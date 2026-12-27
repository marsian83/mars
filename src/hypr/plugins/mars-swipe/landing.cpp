// What the fingers let go of on its way to its place while Reduce motion is on: a distance that shrinks to nothing, never past it and never growing first.
#include "landing.hpp"
#include "mars_hypr/spring_curve.hpp"

#include <hyprutils/animation/Spring.hpp>

namespace mars_swipe {

namespace {

    mars_hypr::SSpring rigid() {
        return mars_hypr::springOf(FEEL_RIGID.response, FEEL_RIGID.damping);
    }

}

// `closing` is the speed toward the place. With damping 1, w0 x the distance is the fastest start that never passes it.
CLanding::CLanding(double left, double closing, double near) :
    m_left(left), m_closing(std::clamp(closing, 0.0, rigid().w0 * std::abs(left))), m_near(near), m_stepped(std::chrono::steady_clock::now()) {}

double CLanding::step() {
    const auto  NOW     = std::chrono::steady_clock::now();
    const auto  ELAPSED = std::chrono::duration<float>(NOW - m_stepped);
    const double WAY    = m_left;
    m_stepped           = NOW;
    if (std::abs(WAY) < m_near)
        return m_left = 0;

    float value = 0.F;
    float speed = sc<float>(m_closing / std::abs(WAY));
    Hyprutils::Animation::advanceSpring(value, speed, mars_hypr::springCurve(rigid(), 1.0), ELAPSED);
    m_left    = WAY * std::max(1.0 - value, 0.0);
    m_closing = speed * std::abs(WAY);
    return std::abs(m_left) < m_near ? m_left = 0 : m_left;
}

}
