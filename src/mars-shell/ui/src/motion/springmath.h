#pragma once

namespace motion {

inline constexpr double kSettledDistance = 1e-3;

bool approach(double &value, double &speed, double target, double response, double dt,
              double settledDistance);
bool step(double &value, double &speed, double target, double k, double c, double dt,
          double settledDistance = kSettledDistance);
void stiffness(double response, double damping, double &k, double &c);

}
