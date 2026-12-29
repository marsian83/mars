// mars_hypr: starting a Hyprland animated variable on a spring with a velocity.
#pragma once

#include <hyprutils/animation/AnimatedVariable.hpp>

#include "reach.hpp"
#include "spring_config.hpp"

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    using Hyprutils::Animation::CBaseAnimatedVariable;

    using SSpringVelocity = SPrivate<struct SpringVelocity, float CBaseAnimatedVariable::*>;
    template struct SReach<SSpringVelocity, &CBaseAnimatedVariable::m_fSpringVelocity>;

    template <typename Var, typename Value>
    void startSpring(Var& var, const Value& from, const Value& goal, const SP<SAnimationPropertyConfig>& config, float velocity) {
        var.setCallbackOnEnd(nullptr);
        var.setValueAndWarp(from);
        var.setConfig(config);
        var = goal;
        var.*reach(SSpringVelocity{}) = velocity;
    }

}

#pragma GCC visibility pop
