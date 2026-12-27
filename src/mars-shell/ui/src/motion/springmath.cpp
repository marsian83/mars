#include "springmath.h"

#include <algorithm>
#include <cmath>

namespace motion {

namespace {

constexpr double kMaxSubStepSeconds = 0.004;
constexpr double kSettledSpeedPerDistance = 10;
constexpr double kNoOvershoot = 1;

}

void stiffness(double response, double damping, double &k, double &c)
{
    const double angularFrequency = 2 * M_PI / response;
    k = angularFrequency * angularFrequency;
    c = 2 * damping * angularFrequency;
}

bool approach(double &value, double &speed, double target, double response, double dt,
              double settledDistance)
{
    double k = 0, c = 0;
    stiffness(response, kNoOvershoot, k, c);
    const double way = target - value;
    const double fastestThatStops = std::sqrt(k) * std::abs(way);
    speed = way > 0 ? std::min(speed, fastestThatStops) : std::max(speed, -fastestThatStops);
    if (step(value, speed, target, k, c, dt, settledDistance) && way * (target - value) > 0)
        return true;
    value = target;
    speed = 0;
    return false;
}

bool step(double &value, double &speed, double target, double k, double c, double dt,
          double settledDistance)
{
    const int subSteps = std::max(1, int(dt / kMaxSubStepSeconds));
    const double h = dt / subSteps;
    for (int i = 0; i < subSteps; ++i) {
        speed += (k * (target - value) - c * speed) * h;
        value += speed * h;
    }
    if (std::abs(target - value) < settledDistance &&
        std::abs(speed) < settledDistance * kSettledSpeedPerDistance) {
        value = target;
        speed = 0;
        return false;
    }
    return true;
}

}
