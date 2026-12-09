#ifndef TIMERS_H
#define TIMERS_H

long long monotonic_ns(void);
void arm_relative(int fd, long long first_ns, long long interval_ns);
void disarm(int fd);
void drain(int fd);

#endif
