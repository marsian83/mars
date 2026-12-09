#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <libudev.h>
#include <poll.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/signalfd.h>
#include <sys/stat.h>
#include <sys/timerfd.h>
#include <sys/wait.h>
#include <time.h>
#include <systemd/sd-login.h>
#include <unistd.h>

#include "camerad.h"

#define CONTROL_BACKLOG 16
#define MOST_POLLED (8 + MOST_CAMERAS * 8 + MOST_CLIENTS)
#define PUBLISH_ROUNDS 4

enum what { UDEV, SIGNALS, LISTENER, FEED_LISTENER, FEED, LOGIN, LEFTOVERS, DEVICE, SAID, UNSENT, GRACE, DEADLINE, RESTART, FILL, RETRY, CLIENT };

struct polled {
	enum what what;
	int index;
};

void say(const char *format, ...)
{
	va_list arguments;
	va_start(arguments, format);
	fputs("mars-camerad: ", stdout);
	vprintf(format, arguments);
	putchar('\n');
	fflush(stdout);
	va_end(arguments);
}

long ms_since(const struct timespec *then)
{
	struct timespec now;
	clock_gettime(CLOCK_MONOTONIC, &now);
	return (now.tv_sec - then->tv_sec) * 1000 + (now.tv_nsec - then->tv_nsec) / 1000000;
}

void set_timer(int fd, int first_ms, int interval_ms)
{
	struct itimerspec spec = {
		.it_value = { first_ms / 1000, (first_ms % 1000) * 1000000L },
		.it_interval = { interval_ms / 1000, (interval_ms % 1000) * 1000000L },
	};
	timerfd_settime(fd, 0, &spec, NULL);
}

bool drain_timer(int fd)
{
	uint64_t expirations;
	return read(fd, &expirations, sizeof(expirations)) == sizeof(expirations);
}

static void directory_from(const char *variable, const char *fallback, char *dir, size_t size)
{
	const char *value = getenv(variable);
	if (!value || !*value)
		value = fallback;
	snprintf(dir, size, "%.*s", (int)strcspn(value, ":"), value);
}

static void stream_path(char *path, size_t size)
{
	char self[DIR_SIZE];
	ssize_t length = readlink("/proc/self/exe", self, sizeof(self) - 1);
	if (length < 0) {
		snprintf(path, size, "mars-camera-stream");
		return;
	}
	self[length] = '\0';
	char *slash = strrchr(self, '/');
	if (slash)
		*slash = '\0';
	snprintf(path, size, "%s/mars-camera-stream", self);
}

static void empty_dir(int at, const char *path, bool inner)
{
	int fd = openat(at, path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
	DIR *dir = fd >= 0 ? fdopendir(fd) : NULL;
	if (!dir) {
		if (fd >= 0)
			close(fd);
		return;
	}
	struct dirent *entry;
	while ((entry = readdir(dir))) {
		if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0)
			continue;
		if (unlinkat(dirfd(dir), entry->d_name, 0) == 0 || errno != EISDIR || inner)
			continue;
		empty_dir(dirfd(dir), entry->d_name, true);
		unlinkat(dirfd(dir), entry->d_name, AT_REMOVEDIR);
	}
	closedir(dir);
}

static bool make_dirs(struct daemon *d)
{
	char conf[FILE_SIZE];
	snprintf(conf, sizeof(conf), "%s/conf", d->state_dir);
	snprintf(d->preview_dir, sizeof(d->preview_dir), "%s/preview", d->runtime_dir);
	if (mkdir(conf, 0700) < 0 && errno != EEXIST)
		return false;
	if (mkdir(d->preview_dir, 0711) < 0 && errno != EEXIST)
		return false;
	if (chmod(d->preview_dir, 0711) < 0)
		return false;
	empty_dir(AT_FDCWD, d->preview_dir, false);
	return true;
}

static int open_socket(struct daemon *d, const char *name, int backlog)
{
	char path[FILE_SIZE];
	snprintf(path, sizeof(path), "%s/%s", d->runtime_dir, name);
	int fd = open_listener(path, backlog);
	if (fd < 0 || chmod(path, 0666) < 0) {
		say("can't listen on %s: %s", path, strerror(errno));
		if (fd >= 0)
			close(fd);
		return -1;
	}
	return fd;
}

static void watch_devices(struct daemon *d)
{
	d->udev = udev_new();
	if (!d->udev) {
		say("no udev: USB cameras aren't looked for");
		return;
	}
	d->udev_monitor = udev_monitor_new_from_netlink(d->udev, "udev");
	if (!d->udev_monitor ||
	    udev_monitor_filter_add_match_subsystem_devtype(d->udev_monitor, "video4linux", NULL) < 0 ||
	    udev_monitor_enable_receiving(d->udev_monitor) < 0) {
		say("no device events: cameras plugged in later aren't seen");
		return;
	}
	d->udev_fd = udev_monitor_get_fd(d->udev_monitor);
}

static void on_udev(struct daemon *d)
{
	bool real = false, made = false;
	struct udev_device *device;
	while ((device = udev_monitor_receive_device(d->udev_monitor))) {
		const char *devpath = udev_device_get_devpath(device);
		if (devpath && strstr(devpath, "/virtual/"))
			made = true;
		else
			real = true;
		udev_device_unref(device);
	}
	if (made)
		retry_pending(d);
	if (real)
		scan_cameras(d);
}

static bool on_signal(struct daemon *d)
{
	struct signalfd_siginfo info;
	if (read(d->signals, &info, sizeof(info)) != sizeof(info))
		return true;
	if (info.ssi_signo != SIGCHLD)
		return false;
	int status;
	pid_t pid;
	while ((pid = waitpid(-1, &status, WNOHANG)) > 0)
		for (int i = 0; i < MOST_CAMERAS; i++)
			if (d->cameras[i].used && d->cameras[i].w.pid == pid)
				on_writer_exit(d, &d->cameras[i], status);
	return true;
}

static void watch(struct pollfd *fds, struct polled *what, int *count, int fd, short events, enum what kind, int index)
{
	if (fd < 0)
		return;
	fds[*count] = (struct pollfd){ .fd = fd, .events = events };
	what[*count] = (struct polled){ .what = kind, .index = index };
	(*count)++;
}

static int fd_of(const struct daemon *d, const struct polled *p)
{
	switch (p->what) {
	case UDEV:
		return d->udev_fd;
	case SIGNALS:
		return d->signals;
	case LISTENER:
		return d->listener;
	case FEED_LISTENER:
		return d->feed_listener;
	case FEED:
		return d->feed;
	case LOGIN:
		return d->login_fd;
	case LEFTOVERS:
		return d->leftover_timer;
	case CLIENT:
		return d->clients[p->index].fd;
	default:
		break;
	}
	const struct camera *c = &d->cameras[p->index];
	if (!c->used)
		return -1;
	switch (p->what) {
	case DEVICE:
		return c->device;
	case SAID:
		return c->w.said;
	case UNSENT:
		return c->w.feed;
	case GRACE:
		return c->grace;
	case DEADLINE:
		return c->deadline;
	case RESTART:
		return c->restart;
	case FILL:
		return c->fill;
	case RETRY:
		return c->retry;
	default:
		return -1;
	}
}

static int gather(struct daemon *d, struct pollfd *fds, struct polled *what)
{
	int count = 0;
	watch(fds, what, &count, d->udev_fd, POLLIN, UDEV, 0);
	watch(fds, what, &count, d->signals, POLLIN, SIGNALS, 0);
	watch(fds, what, &count, d->listener, POLLIN, LISTENER, 0);
	watch(fds, what, &count, d->feed_listener, POLLIN, FEED_LISTENER, 0);
	watch(fds, what, &count, d->feed, (short)(POLLIN | (d->feed_out_length ? POLLOUT : 0)), FEED, 0);
	if (d->login)
		watch(fds, what, &count, d->login_fd, (short)sd_login_monitor_get_events(d->login), LOGIN, 0);
	watch(fds, what, &count, d->leftover_timer, POLLIN, LEFTOVERS, 0);
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (!c->used)
			continue;
		watch(fds, what, &count, c->device, POLLPRI, DEVICE, i);
		watch(fds, what, &count, c->w.said, POLLIN, SAID, i);
		if (c->w.unsent_done < c->w.unsent_length)
			watch(fds, what, &count, c->w.feed, POLLOUT, UNSENT, i);
		watch(fds, what, &count, c->grace, POLLIN, GRACE, i);
		watch(fds, what, &count, c->deadline, POLLIN, DEADLINE, i);
		watch(fds, what, &count, c->restart, POLLIN, RESTART, i);
		watch(fds, what, &count, c->fill, POLLIN, FILL, i);
		watch(fds, what, &count, c->retry, POLLIN, RETRY, i);
	}
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0)
			continue;
		short events = (short)((cl->eof ? 0 : POLLIN) | (cl->out_length ? POLLOUT : 0));
		watch(fds, what, &count, cl->fd, events, CLIENT, i);
	}
	return count;
}

static bool dispatch(struct daemon *d, const struct polled *p, short revents)
{
	struct camera *c = p->what >= DEVICE && p->what <= RETRY ? &d->cameras[p->index] : NULL;
	switch (p->what) {
	case UDEV:
		on_udev(d);
		break;
	case SIGNALS:
		return on_signal(d);
	case LISTENER:
		on_client_arrived(d);
		break;
	case FEED_LISTENER:
		on_feed_arrived(d);
		break;
	case FEED:
		if (revents & POLLOUT)
			flush_feed(d);
		if (d->feed >= 0 && !d->feed_broken && (revents & ~POLLOUT))
			on_feed(d);
		break;
	case LOGIN:
		on_login(d);
		break;
	case LEFTOVERS:
		if (drain_timer(d->leftover_timer))
			remove_leftovers(d);
		break;
	case DEVICE:
		if (revents & POLLPRI)
			on_usage(d, c);
		break;
	case SAID:
		on_said(d, c);
		break;
	case UNSENT:
		flush_unsent(&c->w);
		break;
	case GRACE:
		on_grace(d, c);
		break;
	case DEADLINE:
		on_deadline(d, c);
		break;
	case RESTART:
		on_restart(d, c);
		break;
	case FILL:
		if (drain_timer(c->fill))
			write_fill(d, c);
		break;
	case RETRY:
		if (drain_timer(c->retry))
			retry_camera(d, c);
		break;
	case CLIENT:
		on_client(d, &d->clients[p->index], revents);
		break;
	}
	return true;
}

static void init(struct daemon *d)
{
	d->udev_fd = d->signals = d->listener = d->feed_listener = d->feed = -1;
	d->login_fd = d->leftover_timer = -1;
	for (int i = 0; i < MOST_CLIENTS; i++)
		d->clients[i] = (struct client){ .fd = -1, .preview = -1 };
}

int main(void)
{
	static struct daemon state;
	struct daemon *d = &state;
	init(d);
	d->started_at = time(NULL);
	umask(0077);
	directory_from("STATE_DIRECTORY", "/var/lib/mars-camera", d->state_dir, sizeof(d->state_dir));
	directory_from("RUNTIME_DIRECTORY", "/run/mars-camera", d->runtime_dir, sizeof(d->runtime_dir));
	stream_path(d->stream_path, sizeof(d->stream_path));
	if (!make_dirs(d)) {
		say("can't make the state and runtime folders: %s", strerror(errno));
		return 1;
	}
	read_switch(d);
	read_selected(d);
	prune_confs(d);

	signal(SIGPIPE, SIG_IGN);
	sigset_t mask;
	sigemptyset(&mask);
	sigaddset(&mask, SIGCHLD);
	sigaddset(&mask, SIGTERM);
	sigaddset(&mask, SIGINT);
	sigprocmask(SIG_BLOCK, &mask, NULL);
	d->signals = signalfd(-1, &mask, SFD_CLOEXEC | SFD_NONBLOCK);
	d->leftover_timer = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	if (d->signals < 0 || d->leftover_timer < 0) {
		say("setup: %s", strerror(errno));
		return 1;
	}
	d->listener = open_socket(d, "control", CONTROL_BACKLOG);
	d->feed_listener = open_socket(d, "feed", 1);
	if (d->listener < 0)
		return 1;
	watch_devices(d);
	watch_logins(d);
	read_leftovers(d);
	scan_cameras(d);
	remove_leftovers(d);
	say("%s", d->off ? "started switched off" : "started");
	publish(d);

	for (;;) {
		struct pollfd fds[MOST_POLLED];
		struct polled what[MOST_POLLED];
		int count = gather(d, fds, what);
		if (poll(fds, (nfds_t)count, client_wait_ms(d)) < 0) {
			if (errno == EINTR)
				continue;
			say("poll: %s", strerror(errno));
			break;
		}
		bool going = true;
		for (int i = 0; i < count && going; i++)
			if (fds[i].revents && fd_of(d, &what[i]) == fds[i].fd)
				going = dispatch(d, &what[i], fds[i].revents);
		drop_broken_feed(d);
		for (int round = 0; round < PUBLISH_ROUNDS; round++) {
			bool dropped = drop_clients(d);
			publish(d);
			if (!dropped)
				break;
		}
		if (!going || d->restart_service)
			break;
	}
	stop_all(d);
	if (d->restart_service) {
		say("stopped, to start again with the camera's processing unit");
		return 1;
	}
	say("stopped");
	return 0;
}
