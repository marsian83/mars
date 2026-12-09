#include <stdint.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

#include "nightlight.h"
#include "timers.h"

long long monotonic_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * NS_PER_SECOND + ts.tv_nsec;
}

void arm_relative(int fd, long long first_ns, long long interval_ns) {
    struct itimerspec spec = {
        .it_value = {first_ns / NS_PER_SECOND, first_ns % NS_PER_SECOND},
        .it_interval = {interval_ns / NS_PER_SECOND, interval_ns % NS_PER_SECOND},
    };
    timerfd_settime(fd, 0, &spec, NULL);
}

void disarm(int fd) {
    struct itimerspec spec = {0};
    timerfd_settime(fd, 0, &spec, NULL);
}

void drain(int fd) {
    uint64_t expirations;
    while (read(fd, &expirations, sizeof expirations) > 0)
        ;
}
