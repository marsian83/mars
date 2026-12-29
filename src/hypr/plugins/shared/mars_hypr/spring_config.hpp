// mars_hypr: a spring for Hyprland's animated variables: registering its curve, a config that uses it, one that follows an animation's switch.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/config/shared/animation/AnimationTree.hpp>
#include <hyprland/src/helpers/memory/Memory.hpp>
#include <hyprutils/animation/AnimationConfig.hpp>
#include <hyprutils/animation/AnimationManager.hpp>

#include "spring_curve.hpp"

#include <string>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    using Hyprutils::Animation::SAnimationPropertyConfig;

    inline void registerSpring(const std::string& name, const SSpring& spring, double span) {
        Animation::mgr()->addSpringWithName(name, springCurve(spring, span));
    }

    inline SP<SAnimationPropertyConfig> springConfig(const SP<SAnimationPropertyConfig>& values, const std::string& curve) {
        auto config              = makeShared<SAnimationPropertyConfig>(*values);
        config->overridden       = true;
        config->internalBezier   = curve;
        config->pValues          = config;
        config->pParentAnimation = {};
        return config;
    }

    // The spring in place of the curve of Hyprland's own animation `node`, still off when that one is.
    inline SP<SAnimationPropertyConfig> springOn(const char* node, const std::string& name, const SSpring& spring) {
        constexpr double ALPHA_STEPS = 255;
        const auto       CONFIG      = Config::animationTree()->getAnimationPropertyConfig(node);
        const auto       VALUES      = CONFIG ? CONFIG->pValues.lock() : nullptr;
        if (!CONFIG)
            return nullptr;
        registerSpring(name, spring, ALPHA_STEPS);
        return springConfig(VALUES ? VALUES : CONFIG, "spring:" + name);
    }

}

#pragma GCC visibility pop
