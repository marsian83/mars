#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#include "camerad.h"

#define HANDED_FDS 5
#define MOST_ARGUMENTS 16
#define FEED_PIPE_SIZE (1 << 20)
#define UNIT_LENGTH_SIZE 4
#define STOP_POLL_NS 20000000L
#define INTEL_REGISTRY "/cache/gstreamer-registry-intel.bin"

static bool wanted(const struct daemon *d, const struct camera *c)
{
	return !d->off && c->present && c->device >= 0 && (c->readers > 0 || c->previews > 0);
}

static void hand_over_fds(const int *sources, int count)
{
	int moved[HANDED_FDS];
	for (int i = 0; i < count; i++)
		moved[i] = sources[i] < 0 ? -1 : fcntl(sources[i], F_DUPFD_CLOEXEC, 64);
	for (int i = 0; i < count; i++)
		if (moved[i] >= 0)
			dup2(moved[i], CAMERA_FRAMES_FD + i);
}

static void clear_writer(struct writer *w)
{
	if (w->said >= 0)
		close(w->said);
	if (w->gate >= 0)
		close(w->gate);
	if (w->feed >= 0)
		close(w->feed);
	free(w->unsent);
	*w = (struct writer){ .said = -1, .gate = -1, .feed = -1 };
}

void ask_keyframe(struct daemon *d, struct camera *c)
{
	struct writer *w = &c->w;
	if (!c->want_on || (w->keyframe_asked.tv_sec && ms_since(&w->keyframe_asked) < KEYFRAME_ASK_MS))
		return;
	clock_gettime(CLOCK_MONOTONIC, &w->keyframe_asked);
	send_keyframe(d, c->key + strlen(LINK_PREFIX));
}

static bool psys_came_later(const struct daemon *d)
{
	int fd = open(CAMERA_PSYS, O_RDWR | O_CLOEXEC);
	if (fd >= 0) {
		close(fd);
		return false;
	}
	struct stat made;
	return errno == EPERM && stat(CAMERA_PSYS, &made) == 0 && made.st_mtime >= d->started_at;
}

static void use_intel(const struct daemon *d)
{
	char registry[DIR_SIZE + sizeof(INTEL_REGISTRY)];
	snprintf(registry, sizeof(registry), "%s" INTEL_REGISTRY, d->state_dir);
	setenv("LD_LIBRARY_PATH", CAMERA_INTEL_DIR "/lib", 1);
	setenv("GST_PLUGIN_PATH", CAMERA_INTEL_DIR "/lib/gstreamer-1.0", 1);
	setenv("CAMERA_CFG_PATH", CAMERA_INTEL_DIR "/etc/camera/ipu7x/", 1);
	setenv("GST_REGISTRY", registry, 1);
}

static void rest(struct camera *c)
{
	c->w.resting = true;
	c->failed = true;
	set_timer(c->restart, c->backoff_ms, 0);
	c->backoff_ms = c->backoff_ms * 2 < RESTART_LONGEST_MS ? c->backoff_ms * 2 : RESTART_LONGEST_MS;
}

static void close_ends(const int *ends, size_t count)
{
	for (size_t i = 0; i < count; i++)
		if (ends[i] >= 0)
			close(ends[i]);
}

static void start_writer(struct daemon *d, struct camera *c)
{
	struct writer *w = &c->w;
	bool link = c->kind == LINK;
	if (c->kind == BUILTIN && psys_came_later(d)) {
		say("%s came after the service started, which keeps it out; starting again", CAMERA_PSYS);
		d->restart_service = true;
		return;
	}
	if (c->held < 0 && !make_held(c))
		say("%s: no held frame: %s", c->key, strerror(errno));
	int said[2] = { -1, -1 }, gate[2] = { -1, -1 }, feed[2] = { -1, -1 };
	if (pipe2(said, O_CLOEXEC) < 0 || pipe2(gate, O_CLOEXEC) < 0 || (link && pipe2(feed, O_CLOEXEC) < 0)) {
		say("%s: pipes: %s; trying again in %d s", c->key, strerror(errno), c->backoff_ms / 1000);
		int ends[] = { said[0], said[1], gate[0], gate[1], feed[0], feed[1] };
		close_ends(ends, sizeof(ends) / sizeof(*ends));
		rest(c);
		return;
	}
	if (c->preview_folder[0])
		unlink(c->preview_path);
	c->preview_ready = false;
	c->framing_said[0] = '\0';
	c->let_in_count = 0;
	allow_preview(d, c);
	pid_t pid = fork();
	if (pid < 0) {
		say("%s: fork: %s; trying again in %d s", c->key, strerror(errno), c->backoff_ms / 1000);
		int ends[] = { said[0], said[1], gate[0], gate[1], feed[0], feed[1] };
		close_ends(ends, sizeof(ends) / sizeof(*ends));
		rest(c);
		return;
	}
	if (pid == 0) {
		sigset_t none;
		sigemptyset(&none);
		sigprocmask(SIG_SETMASK, &none, NULL);
		signal(SIGPIPE, SIG_DFL);
		if (c->kind == BUILTIN)
			use_intel(d);
		int fds[] = { c->device, said[1], gate[0], c->held, feed[0] };
		hand_over_fds(fds, link ? HANDED_FDS : HANDED_FDS - 1);
		const char *arguments[MOST_ARGUMENTS];
		int n = 0;
		arguments[n++] = "mars-camera-stream";
		arguments[n++] = "--camera";
		arguments[n++] = c->key;
		arguments[n++] = "--kind";
		arguments[n++] = kind_name(c->kind);
		arguments[n++] = "--conf";
		arguments[n++] = c->conf_path;
		if (c->kind == USB) {
			arguments[n++] = "--device";
			arguments[n++] = c->node;
		}
		if (c->preview_folder[0]) {
			arguments[n++] = "--preview";
			arguments[n++] = c->preview_path;
		}
		arguments[n] = NULL;
		execv(d->stream_path, (char *const *)arguments);
		perror("mars-camerad: exec mars-camera-stream");
		_exit(127);
	}
	close(said[1]);
	close(gate[0]);
	*w = (struct writer){ .pid = pid, .said = said[0], .gate = gate[1], .feed = feed[1] };
	fcntl(w->said, F_SETFL, O_NONBLOCK);
	fcntl(w->gate, F_SETFL, O_NONBLOCK);
	if (link) {
		close(feed[0]);
		fcntl(w->feed, F_SETFL, O_NONBLOCK);
		fcntl(w->feed, F_SETPIPE_SZ, FEED_PIPE_SIZE);
		w->needs_keyframe = true;
		ask_keyframe(d, c);
	}
	clock_gettime(CLOCK_MONOTONIC, &w->started);
	say("%s: stream started (%d)", c->key, pid);
}

void stop_writer(struct camera *c)
{
	struct writer *w = &c->w;
	if (w->pid <= 0 || w->stopping)
		return;
	char shut = CAMERA_GATE_CLOSE;
	ssize_t wrote = w->gate >= 0 ? write(w->gate, &shut, 1) : 0;
	(void)wrote;
	if (kill(w->pid, SIGTERM) < 0)
		return;
	w->stopping = true;
	set_timer(c->deadline, KILL_AFTER_MS, 0);
}

void on_deadline(struct daemon *d, struct camera *c)
{
	(void)d;
	if (!drain_timer(c->deadline) || c->w.pid <= 0 || !c->w.stopping)
		return;
	say("%s: the stream didn't stop in %d ms; killing it", c->key, KILL_AFTER_MS);
	kill(c->w.pid, SIGKILL);
}

static void open_gate(struct camera *c)
{
	struct writer *w = &c->w;
	char open = CAMERA_GATE_OPEN;
	if (write(w->gate, &open, 1) != 1)
		return;
	w->open = true;
	say("%s: showing (%s)", c->key, w->engine);
}

static void writer_closed(struct camera *c, bool held)
{
	c->w.open = false;
	if (held && c->held_frame)
		c->held_valid = true;
}

void forget_held(struct camera *c)
{
	if (!c->held_valid)
		return;
	c->held_valid = false;
	if (ftruncate(c->held, 0) < 0 || ftruncate(c->held, (off_t)c->held_size) < 0)
		say("%s: held frame: %s", c->key, strerror(errno));
}

void write_fill(struct daemon *d, struct camera *c)
{
	if (c->device < 0)
		return;
	const char *frame = c->held_valid && !d->off && c->present ? c->held_frame : NULL;
	if (!frame) {
		if (!c->black)
			c->black = black_frame(c->frame_size);
		frame = c->black;
	}
	if (frame && write(c->device, frame, c->frame_size) < 0 && errno != EAGAIN)
		say("%s: fill frame: %s", c->key, strerror(errno));
}

static void update_fill(struct daemon *d, struct camera *c)
{
	int interval = 0;
	if (c->device >= 0 && c->readers > 0) {
		if (d->off || !c->present)
			interval = BLACK_INTERVAL_MS;
		else if (!c->w.open)
			interval = c->held_valid ? HELD_REWRITE_MS : BLACK_INTERVAL_MS;
	}
	if (interval == c->fill_interval)
		return;
	c->fill_interval = interval;
	if (interval) {
		write_fill(d, c);
	} else {
		free(c->black);
		c->black = NULL;
	}
	set_timer(c->fill, interval, interval);
}

static void update_want(struct daemon *d, struct camera *c)
{
	if (c->kind != LINK)
		return;
	bool on = d->feed >= 0 && c->present && !d->off && (wanted(d, c) || (c->w.pid > 0 && !c->w.stopping));
	if (on == c->want_on)
		return;
	c->want_on = on;
	send_want(d, on, c->key + strlen(LINK_PREFIX));
	if (on) {
		c->w.needs_keyframe = true;
		ask_keyframe(d, c);
	}
}

void reconcile(struct daemon *d, struct camera *c)
{
	struct writer *w = &c->w;
	if (!wanted(d, c)) {
		if (d->off || !c->present) {
			stop_writer(c);
		} else if (w->pid > 0 && !c->grace_armed) {
			set_timer(c->grace, STOP_GRACE_MS, 0);
			c->grace_armed = true;
		}
		if (w->pid <= 0) {
			forget_held(c);
			c->failed = false;
		}
	} else {
		if (c->grace_armed) {
			set_timer(c->grace, 0, 0);
			c->grace_armed = false;
		}
		if (w->pid <= 0 && !w->resting)
			start_writer(d, c);
		else if (w->ready && !w->open && !w->stopping && !w->leaving)
			open_gate(c);
	}
	update_want(d, c);
	update_fill(d, c);
}

void reconcile_all(struct daemon *d)
{
	for (int i = 0; i < MOST_CAMERAS; i++)
		if (d->cameras[i].used)
			reconcile(d, &d->cameras[i]);
}

static void on_said_line(struct daemon *d, struct camera *c, const char *line)
{
	struct writer *w = &c->w;
	size_t ready_length = strlen(CAMERA_SAID_READY);
	if (strncmp(line, CAMERA_SAID_READY, ready_length) == 0) {
		snprintf(w->engine, sizeof(w->engine), "%s", line[ready_length] ? line + ready_length + 1 : "");
		w->ready = true;
		if (!w->announced) {
			w->announced = true;
			say("%s: first frame after %ld ms (%s)", c->key, ms_since(&w->started), w->engine);
		}
		c->failed = false;
	} else if (strcmp(line, CAMERA_SAID_PREVIEW) == 0) {
		preview_said(d, c);
	} else if (strncmp(line, CAMERA_SAID_FRAMING " ", strlen(CAMERA_SAID_FRAMING) + 1) == 0) {
		snprintf(c->framing_said, sizeof(c->framing_said), "%s", line + strlen(CAMERA_SAID_FRAMING) + 1);
	} else if (strcmp(line, CAMERA_SAID_HELD) == 0 || strcmp(line, CAMERA_SAID_SHUT) == 0) {
		w->leaving = !w->stopping;
		w->ready = false;
		if (w->open)
			writer_closed(c, strcmp(line, CAMERA_SAID_HELD) == 0);
	}
}

void on_said(struct daemon *d, struct camera *c)
{
	struct writer *w = &c->w;
	char chunk[512];
	ssize_t got;
	while ((got = read(w->said, chunk, sizeof(chunk))) > 0) {
		for (ssize_t i = 0; i < got; i++) {
			if (chunk[i] != '\n') {
				if (w->line_length + 1 < sizeof(w->line))
					w->line[w->line_length++] = chunk[i];
				continue;
			}
			w->line[w->line_length] = '\0';
			w->line_length = 0;
			on_said_line(d, c, w->line);
		}
	}
	if (got == 0) {
		close(w->said);
		w->said = -1;
	}
	reconcile(d, c);
}

void on_writer_exit(struct daemon *d, struct camera *c, int status)
{
	struct writer *w = &c->w;
	bool stopped = w->stopping;
	bool ran_long = ms_since(&w->started) >= RAN_LONG_MS;
	set_timer(c->deadline, 0, 0);
	if (w->open)
		writer_closed(c, false);
	clear_writer(w);
	preview_ended(d, c);
	if (ran_long)
		c->backoff_ms = RESTART_DELAY_MS;
	bool restart_now = stopped || (WIFEXITED(status) && WEXITSTATUS(status) == CAMERA_EXIT_RESTART_NOW);
	if (restart_now) {
		say("%s: stream ended", c->key);
	} else {
		if (WIFSIGNALED(status))
			say("%s: stream failed (signal %d); trying again in %d s", c->key, WTERMSIG(status), c->backoff_ms / 1000);
		else
			say("%s: stream failed (%d); trying again in %d s", c->key, WEXITSTATUS(status), c->backoff_ms / 1000);
		rest(c);
	}
	reconcile(d, c);
	settle_camera(d, c);
}

void on_usage(struct daemon *d, struct camera *c)
{
	struct v4l2_event event;
	unsigned count = c->readers;
	bool arrived = false;
	do {
		if (ioctl(c->device, VIDIOC_DQEVENT, &event) < 0)
			break;
		if (event.type == CLIENT_USAGE_EVENT) {
			unsigned now;
			memcpy(&now, &event.u, sizeof(now));
			arrived |= now > count;
			count = now;
		}
	} while (event.pending > 0);
	if (arrived && d->off && c->present)
		notice(d, "blocked\t%s", c->key);
	c->readers = count;
	reconcile(d, c);
	settle_camera(d, c);
}

void on_grace(struct daemon *d, struct camera *c)
{
	if (!drain_timer(c->grace))
		return;
	c->grace_armed = false;
	stop_writer(c);
	reconcile(d, c);
}

void on_restart(struct daemon *d, struct camera *c)
{
	if (!drain_timer(c->restart))
		return;
	c->w.resting = false;
	reconcile(d, c);
}

static void forget_writer(struct daemon *d, pid_t pid)
{
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (!c->used || c->w.pid <= 0 || (pid > 0 && c->w.pid != pid))
			continue;
		if (pid <= 0) {
			say("%s: the stream didn't stop in %d ms; killing it", c->key, KILL_AFTER_MS);
			kill(c->w.pid, SIGKILL);
		}
		clear_writer(&c->w);
		preview_ended(d, c);
	}
}

void stop_all(struct daemon *d)
{
	int running = 0;
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (c->used && c->w.pid > 0) {
			stop_writer(c);
			running++;
		}
	}
	struct timespec since;
	clock_gettime(CLOCK_MONOTONIC, &since);
	while (running > 0 && ms_since(&since) < KILL_AFTER_MS) {
		pid_t pid = waitpid(-1, NULL, WNOHANG);
		if (pid < 0 && errno != EINTR)
			break;
		if (pid > 0) {
			forget_writer(d, pid);
			running--;
			continue;
		}
		nanosleep(&(struct timespec){ .tv_nsec = STOP_POLL_NS }, NULL);
	}
	forget_writer(d, 0);
}

void flush_unsent(struct writer *w)
{
	while (w->unsent_done < w->unsent_length) {
		ssize_t sent = write(w->feed, w->unsent + w->unsent_done, w->unsent_length - w->unsent_done);
		if (sent < 0 && errno == EINTR)
			continue;
		if (sent < 0 && errno != EAGAIN) {
			w->unsent_length = w->unsent_done = 0;
			w->needs_keyframe = true;
			return;
		}
		if (sent <= 0)
			return;
		w->unsent_done += (size_t)sent;
	}
	w->unsent_length = w->unsent_done = 0;
}

void forward_unit(struct daemon *d, struct camera *c, const uint8_t *unit, size_t length)
{
	struct writer *w = &c->w;
	if (w->pid <= 0 || w->feed < 0)
		return;
	bool keyframe = unit[0] & CAMERA_KEYFRAME_BIT;
	if (w->unsent_done < w->unsent_length)
		w->needs_keyframe = true;
	if (w->needs_keyframe && (!keyframe || w->unsent_done < w->unsent_length)) {
		ask_keyframe(d, c);
		return;
	}
	w->needs_keyframe = false;
	uint32_t size = (uint32_t)length;
	uint8_t header[UNIT_LENGTH_SIZE] = { size, size >> 8, size >> 16, size >> 24 };
	struct iovec parts[] = { { header, sizeof(header) }, { (void *)unit, length } };
	ssize_t sent = writev(w->feed, parts, 2);
	size_t total = sizeof(header) + length;
	if (sent < 0) {
		w->needs_keyframe = true;
		return;
	}
	if ((size_t)sent == total)
		return;
	char *unsent = realloc(w->unsent, total);
	if (!unsent) {
		w->needs_keyframe = true;
		return;
	}
	w->unsent = unsent;
	memcpy(unsent, header, sizeof(header));
	memcpy(unsent + sizeof(header), unit, length);
	w->unsent_length = total;
	w->unsent_done = (size_t)sent;
}
