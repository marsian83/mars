#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <libudev.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/timerfd.h>
#include <unistd.h>

#include "camerad.h"

#define LOOPBACK_CONTROL "/dev/v4l2loopback"
#define LOOPBACK_MAGIC '~'
#define MOST_OPEN_TRIES 20
#define SERIAL_SIZE 128
#define ID_SIZE 8
#define LEAST_FPS 23.9
#define LOOPBACK_OPENERS 16
#define USB_NAME "USB Camera"
#define ACPI_PREFIX "acpi:"
#define PORT_KEY_SIZE (KEY_SIZE - sizeof("usb:" ":" "@") - 2 * (ID_SIZE - 1) + 1)
#define USB_CAMERA_DRIVER "uvcvideo"
#define REPLACEMENT "\xEF\xBF\xBD"

struct loopback_config {
	int32_t output_nr;
	int32_t unused;
	char card_label[32];
	uint32_t min_width;
	uint32_t max_width;
	uint32_t min_height;
	uint32_t max_height;
	int32_t max_buffers;
	int32_t max_openers;
	int32_t debug;
	int32_t announce_all_caps;
};

#define LOOPBACK_CTL_ADD _IOW(LOOPBACK_MAGIC, 1, struct loopback_config)
#define LOOPBACK_CTL_REMOVE _IOW(LOOPBACK_MAGIC, 2, uint32_t)
#define LOOPBACK_CTL_QUERY _IOWR(LOOPBACK_MAGIC, 3, struct loopback_config)

struct found {
	char syspath[SYSPATH_SIZE];
	char node[NODE_SIZE];
	int index;
	char vendor[ID_SIZE];
	char product[ID_SIZE];
	char serial[SERIAL_SIZE];
	char name[NAME_SIZE];
	char id_path[PORT_KEY_SIZE];
	int interface;
	bool colour;
};

struct mode {
	unsigned width;
	unsigned height;
	double fps;
	int rank;
};

static const uint32_t usable_formats[] = { V4L2_PIX_FMT_YUYV, V4L2_PIX_FMT_NV12, V4L2_PIX_FMT_MJPEG };

static bool offers_format(int fd, uint32_t format);

char *black_frame(size_t size)
{
	char *frame = malloc(size);
	if (!frame)
		return NULL;
	for (size_t i = 0; i + 1 < size; i += 2) {
		frame[i] = 0x10;
		frame[i + 1] = (char)0x80;
	}
	return frame;
}

static size_t utf8_cut(const char *text, size_t most)
{
	size_t length = strlen(text);
	if (length <= most)
		return length;
	while (most > 0 && ((unsigned char)text[most] & 0xC0) == 0x80)
		most--;
	return most;
}

static size_t utf8_length(const unsigned char *p)
{
	if (p[0] < 0x80)
		return 1;
	size_t length;
	uint32_t code, least;
	if ((p[0] & 0xE0) == 0xC0) {
		length = 2;
		code = p[0] & 0x1F;
		least = 0x80;
	} else if ((p[0] & 0xF0) == 0xE0) {
		length = 3;
		code = p[0] & 0x0F;
		least = 0x800;
	} else if ((p[0] & 0xF8) == 0xF0) {
		length = 4;
		code = p[0] & 0x07;
		least = 0x10000;
	} else {
		return 0;
	}
	for (size_t i = 1; i < length; i++) {
		if ((p[i] & 0xC0) != 0x80)
			return 0;
		code = code << 6 | (p[i] & 0x3F);
	}
	if (code < least || code > 0x10FFFF || (code >= 0xD800 && code <= 0xDFFF) || (code >= 0x80 && code < 0xA0))
		return 0;
	return length;
}

void clean_text(char *out, size_t size, const char *from)
{
	size_t length = 0;
	for (const unsigned char *p = (const unsigned char *)from; *p;) {
		size_t step = utf8_length(p);
		const char *piece = (const char *)p;
		size_t piece_length = step;
		if (!step) {
			piece = REPLACEMENT;
			piece_length = strlen(REPLACEMENT);
			step = 1;
		} else if (step == 1 && (*p < 0x20 || *p == 0x7f)) {
			piece = " ";
		}
		if (length + piece_length >= size)
			break;
		memcpy(out + length, piece, piece_length);
		length += piece_length;
		p += step;
	}
	out[length] = '\0';
}

static uint32_t utf8_code(const unsigned char *p, size_t length)
{
	static const unsigned char lead_bits[] = { 0, 0x7F, 0x1F, 0x0F, 0x07 };
	uint32_t code = p[0] & lead_bits[length];
	for (size_t i = 1; i < length; i++)
		code = code << 6 | (p[i] & 0x3F);
	return code;
}

enum shown { SHOWN, BLANK, HIDDEN, MARK };

static bool between(uint32_t code, uint32_t first, uint32_t last)
{
	return code >= first && code <= last;
}

static enum shown how_shown(uint32_t code)
{
	if (code <= 0x20 || code == 0x7F || between(code, 0x80, 0x9F))
		return BLANK;
	if (code == 0xA0 || code == 0x1680 || between(code, 0x2000, 0x200A) || code == 0x2028 || code == 0x2029 ||
	    code == 0x202F || code == 0x205F || code == 0x3000)
		return BLANK;
	if (code == 0xAD || code == 0x34F || between(code, 0x600, 0x605) || code == 0x61C || code == 0x6DD ||
	    code == 0x70F || between(code, 0x890, 0x891) || code == 0x8E2 || code == 0x115F || code == 0x1160 ||
	    between(code, 0x17B4, 0x17B5) || between(code, 0x180B, 0x180F) || between(code, 0x200B, 0x200C) ||
	    between(code, 0x200E, 0x200F) || between(code, 0x202A, 0x202E) || between(code, 0x2060, 0x206F) ||
	    code == 0x2800 || code == 0x3164 || between(code, 0xFE00, 0xFE0D) || code == 0xFEFF || code == 0xFFA0 ||
	    between(code, 0xFFF0, 0xFFFC) || code == 0x110BD || code == 0x110CD || between(code, 0x13430, 0x1345F) ||
	    between(code, 0x1BCA0, 0x1BCA3) || code == 0x1D159 || between(code, 0x1D173, 0x1D17A) ||
	    between(code, 0xE0000, 0xE0FFF))
		return HIDDEN;
	if (between(code, 0xE000, 0xF8FF) || between(code, 0xF0000, 0x10FFFF) || between(code, 0xFDD0, 0xFDEF) ||
	    (code & 0xFFFE) == 0xFFFE)
		return HIDDEN;
	if (between(code, 0x300, 0x36F) || between(code, 0x1AB0, 0x1AFF) || between(code, 0x1DC0, 0x1DFF) ||
	    between(code, 0x20D0, 0x20FF) || between(code, 0xFE20, 0xFE2F))
		return MARK;
	return SHOWN;
}

static bool joins_emoji(uint32_t before, const unsigned char *after)
{
	size_t step = *after ? utf8_length(after) : 0;
	if (before < 0x2000 || step < 3)
		return false;
	uint32_t code = utf8_code(after, step);
	return code >= 0x2000 && how_shown(code) == SHOWN;
}

bool clean_key(const char *key)
{
	for (const unsigned char *p = (const unsigned char *)key; *p;) {
		size_t step = utf8_length(p);
		if (!step)
			return false;
		uint32_t code = utf8_code(p, step);
		if ((code != ' ' && how_shown(code) == BLANK) || how_shown(code) == HIDDEN || code == 0x200D)
			return false;
		p += step;
	}
	return key[0] != '\0';
}

static void plain_name(char *name, size_t size, const char *from)
{
	size_t length = 0, marks = 0;
	bool blank = false;
	uint32_t last = 0;
	for (const unsigned char *p = (const unsigned char *)from; *p;) {
		size_t step = utf8_length(p);
		const char *piece = (const char *)p;
		size_t piece_length = step;
		uint32_t code = 0xFFFD;
		if (step) {
			code = utf8_code(p, step);
		} else {
			piece = REPLACEMENT;
			piece_length = strlen(REPLACEMENT);
			step = 1;
		}
		p += step;
		enum shown shown = how_shown(code);
		if (code == 0x200D)
			shown = joins_emoji(last, p) ? SHOWN : HIDDEN;
		if (shown == MARK)
			shown = length && !blank && ++marks <= 2 ? SHOWN : HIDDEN;
		else if (shown != HIDDEN)
			marks = 0;
		if (shown == HIDDEN)
			continue;
		if (shown == BLANK) {
			blank = length > 0;
			continue;
		}
		if (length + (blank ? 1 : 0) + piece_length >= size)
			break;
		if (blank)
			name[length++] = ' ';
		blank = false;
		memcpy(name + length, piece, piece_length);
		length += piece_length;
		last = code;
	}
	name[length] = '\0';
}

static void camera_name(char *name, size_t size, enum kind kind, const char *from)
{
	char plain[NAME_SIZE];
	plain_name(plain, sizeof(plain), from);
	if (kind != LINK) {
		snprintf(name, size, "%s", plain);
		return;
	}
	const char *shown = plain[0] ? plain : LINK_NAME;
	size_t room = size - 1 - strlen(LINK_MARK);
	snprintf(name, size, LINK_MARK "%.*s", (int)utf8_cut(shown, room), shown);
}

struct camera *find_camera(struct daemon *d, const char *key)
{
	for (int i = 0; i < MOST_CAMERAS; i++)
		if (d->cameras[i].used && strcmp(d->cameras[i].key, key) == 0)
			return &d->cameras[i];
	return NULL;
}

static bool boot_id(char *id, size_t size)
{
	FILE *file = fopen("/proc/sys/kernel/random/boot_id", "r");
	if (!file)
		return false;
	bool read = fgets(id, (int)size, file) != NULL;
	fclose(file);
	if (read)
		id[strcspn(id, "\n")] = '\0';
	return read;
}

static void write_records(struct daemon *d)
{
	char path[FILE_SIZE], temporary[FILE_SIZE + 8], id[64];
	if (!boot_id(id, sizeof(id)))
		return;
	snprintf(path, sizeof(path), "%s/loopbacks", d->state_dir);
	snprintf(temporary, sizeof(temporary), "%s.new", path);
	FILE *file = fopen(temporary, "w");
	if (!file)
		return;
	fprintf(file, "%s\n", id);
	for (int i = 0; i < MOST_CAMERAS; i++) {
		const struct camera *c = &d->cameras[i];
		if (c->used && c->number >= 0)
			fprintf(file, "%d\t%s\t%s\n", c->number, c->label, c->key);
	}
	for (int i = 0; i < d->leftover_count; i++)
		fprintf(file, "%d\t%s\t%s\n", d->leftovers[i].number, d->leftovers[i].label, d->leftovers[i].key);
	if (fclose(file) == 0)
		rename(temporary, path);
	else
		unlink(temporary);
}

static int loopback_ioctl(unsigned long request, void *argument)
{
	int control = open(LOOPBACK_CONTROL, O_RDWR | O_CLOEXEC);
	if (control < 0)
		return -1;
	int result = ioctl(control, request, argument);
	int saved = errno;
	close(control);
	errno = saved;
	return result;
}

static int make_loopback(const char *label)
{
	struct loopback_config config = {
		.output_nr = -1,
		.unused = -1,
		.max_buffers = -1,
		.max_openers = LOOPBACK_OPENERS,
		.announce_all_caps = 1,
	};
	snprintf(config.card_label, sizeof(config.card_label), "%s", label);
	return loopback_ioctl(LOOPBACK_CTL_ADD, &config);
}

static int remove_loopback(int number)
{
	return loopback_ioctl(LOOPBACK_CTL_REMOVE, (void *)(uintptr_t)(uint32_t)number);
}

static bool loopback_label(int number, char *label, size_t size)
{
	struct loopback_config config = { .output_nr = number, .unused = -1 };
	if (loopback_ioctl(LOOPBACK_CTL_QUERY, &config) < 0)
		return false;
	snprintf(label, size, "%.*s", (int)sizeof(config.card_label), config.card_label);
	return true;
}

void read_leftovers(struct daemon *d)
{
	char path[FILE_SIZE], line[LINE_SIZE], id[64];
	snprintf(path, sizeof(path), "%s/loopbacks", d->state_dir);
	FILE *file = fopen(path, "r");
	if (!file)
		return;
	bool same_boot = fgets(line, sizeof(line), file) && boot_id(id, sizeof(id));
	if (same_boot) {
		line[strcspn(line, "\n")] = '\0';
		same_boot = strcmp(line, id) == 0;
	}
	if (!same_boot) {
		fclose(file);
		return;
	}
	while (fgets(line, sizeof(line), file) && d->leftover_count < MOST_LEFTOVERS) {
		line[strcspn(line, "\n")] = '\0';
		char *rest = line;
		char *number_text = strsep(&rest, "\t");
		char *label = strsep(&rest, "\t");
		if (!label || !rest)
			continue;
		char *end;
		long number = strtol(number_text, &end, 10);
		char now[LABEL_SIZE];
		if (*end || number < 0 || number > INT_MAX || !loopback_label((int)number, now, sizeof(now)) ||
		    strcmp(now, label) != 0)
			continue;
		struct leftover *left = &d->leftovers[d->leftover_count++];
		left->number = (int)number;
		snprintf(left->label, sizeof(left->label), "%s", label);
		snprintf(left->key, sizeof(left->key), "%s", rest);
	}
	fclose(file);
}

static int take_leftover(struct daemon *d, const char *key, char *label, size_t size)
{
	for (int i = 0; i < d->leftover_count; i++) {
		if (strcmp(d->leftovers[i].key, key) != 0)
			continue;
		if (strncmp(key, LINK_PREFIX, strlen(LINK_PREFIX)) == 0 &&
		    strncmp(d->leftovers[i].label, LINK_MARK, strlen(LINK_MARK)) != 0)
			return -1;
		int number = d->leftovers[i].number;
		snprintf(label, size, "%s", d->leftovers[i].label);
		d->leftovers[i] = d->leftovers[--d->leftover_count];
		return number;
	}
	return -1;
}

static void give_back(struct daemon *d, const struct camera *c)
{
	if (d->leftover_count == MOST_LEFTOVERS)
		return;
	struct leftover *left = &d->leftovers[d->leftover_count++];
	*left = (struct leftover){ .number = c->number };
	snprintf(left->label, sizeof(left->label), "%s", c->label);
	snprintf(left->key, sizeof(left->key), "%s", c->key);
}

void remove_leftovers(struct daemon *d)
{
	d->leftover_armed = false;
	for (int i = d->leftover_count - 1; i >= 0; i--) {
		if (remove_loopback(d->leftovers[i].number) < 0 && errno == EBUSY)
			continue;
		say("removed /dev/video%d (%s), no camera's now", d->leftovers[i].number, d->leftovers[i].label);
		d->leftovers[i] = d->leftovers[--d->leftover_count];
	}
	if (d->leftover_count > 0) {
		set_timer(d->leftover_timer, REMOVE_RETRY_MS, 0);
		d->leftover_armed = true;
	}
	write_records(d);
}

typedef bool name_taken(const struct daemon *d, const struct camera *self, const char *name);

static bool label_taken(const struct daemon *d, const struct camera *self, const char *label)
{
	for (int i = 0; i < MOST_CAMERAS; i++) {
		const struct camera *c = &d->cameras[i];
		if (c->used && c != self && c->number >= 0 &&
		    (strcmp(c->label, label) == 0 || strcmp(c->shown_name, label) == 0))
			return true;
	}
	for (int i = 0; i < d->leftover_count; i++)
		if (strcmp(d->leftovers[i].label, label) == 0)
			return true;
	return false;
}

static bool shown_name_taken(const struct daemon *d, const struct camera *self, const char *name)
{
	for (int i = 0; i < MOST_CAMERAS; i++) {
		const struct camera *c = &d->cameras[i];
		if (c->used && c != self && c->number >= 0 && strcmp(c->shown_name, name) == 0)
			return true;
	}
	return false;
}

static void unique_name(const struct daemon *d, const struct camera *c, char *out, name_taken *taken)
{
	for (int n = 1; n < 100; n++) {
		char name[LABEL_SIZE], suffix[8] = "";
		if (n > 1)
			snprintf(suffix, sizeof(suffix), " %d", n);
		size_t room = LABEL_SIZE - 1 - strlen(suffix);
		snprintf(name, sizeof(name), "%.*s%s", (int)utf8_cut(c->name, room), c->name, suffix);
		if (!taken(d, c, name)) {
			memcpy(out, name, sizeof(name));
			return;
		}
	}
	snprintf(out, LABEL_SIZE, "%.*s", (int)utf8_cut(c->key, LABEL_SIZE - 1), c->key);
}

static void make_label(struct daemon *d, struct camera *c)
{
	unique_name(d, c, c->label, label_taken);
	memcpy(c->shown_name, c->label, sizeof(c->shown_name));
}

static void rename_camera(struct daemon *d, struct camera *c, const char *name)
{
	char plain[NAME_SIZE];
	camera_name(plain, sizeof(plain), c->kind, name);
	if (!plain[0] || strcmp(plain, c->name) == 0)
		return;
	memcpy(c->name, plain, sizeof(c->name));
	if (c->number >= 0)
		unique_name(d, c, c->shown_name, shown_name_taken);
	say("%s is now called %s", c->key, c->name);
}

bool make_held(struct camera *c)
{
	int fd = memfd_create("mars-camera-held", MFD_CLOEXEC);
	if (fd < 0)
		return false;
	char *frame = MAP_FAILED;
	if (ftruncate(fd, (off_t)c->frame_size) == 0)
		frame = mmap(NULL, c->frame_size, PROT_READ, MAP_SHARED, fd, 0);
	if (frame == MAP_FAILED) {
		int saved = errno;
		close(fd);
		errno = saved;
		return false;
	}
	c->held = fd;
	c->held_frame = frame;
	c->held_size = c->frame_size;
	return true;
}

static void drop_loopback(struct daemon *d, struct camera *c)
{
	if (c->number < 0)
		return;
	if (remove_loopback(c->number) == 0) {
		say("%s: removed %s", c->key, c->device_path);
	} else {
		give_back(d, c);
		if (!d->leftover_armed) {
			set_timer(d->leftover_timer, REMOVE_RETRY_MS, 0);
			d->leftover_armed = true;
		}
	}
	c->number = -1;
	write_records(d);
}

static int open_writer(struct camera *c)
{
	int fd = open(c->device_path, O_RDWR | O_CLOEXEC);
	if (fd < 0)
		return -1;
	struct v4l2_format format = { .type = V4L2_BUF_TYPE_VIDEO_OUTPUT };
	bool same = ioctl(fd, VIDIOC_G_FMT, &format) == 0 && format.fmt.pix.width == c->width &&
		    format.fmt.pix.height == c->height && format.fmt.pix.pixelformat == V4L2_PIX_FMT_YUYV;
	if (!same) {
		format = (struct v4l2_format){ .type = V4L2_BUF_TYPE_VIDEO_OUTPUT };
		format.fmt.pix.width = c->width;
		format.fmt.pix.height = c->height;
		format.fmt.pix.pixelformat = V4L2_PIX_FMT_YUYV;
		format.fmt.pix.field = V4L2_FIELD_NONE;
		format.fmt.pix.bytesperline = c->width * 2;
		format.fmt.pix.sizeimage = c->width * c->height * 2;
		format.fmt.pix.colorspace = V4L2_COLORSPACE_SRGB;
		if (ioctl(fd, VIDIOC_S_FMT, &format) < 0) {
			int saved = errno;
			close(fd);
			errno = saved;
			return -1;
		}
	}
	c->frame_size = (size_t)c->width * c->height * 2;
	struct v4l2_event_subscription subscription = {
		.type = CLIENT_USAGE_EVENT,
		.flags = V4L2_EVENT_SUB_FL_SEND_INITIAL,
	};
	if (ioctl(fd, VIDIOC_SUBSCRIBE_EVENT, &subscription) < 0) {
		int saved = errno;
		close(fd);
		errno = saved;
		return -1;
	}
	return fd;
}

static void retry_later(struct camera *c, int ms)
{
	set_timer(c->retry, ms, 0);
	c->retry_armed = true;
}

static bool open_loopback(struct daemon *d, struct camera *c)
{
	snprintf(c->device_path, sizeof(c->device_path), "/dev/video%d", c->number);
	c->device = open_writer(c);
	if (c->device < 0) {
		bool soon = errno == EACCES || errno == ENOENT;
		if (soon && ++c->open_tries < MOST_OPEN_TRIES) {
			retry_later(c, RETRY_MS);
			return true;
		}
		say("%s: can't open %s for writing: %s", c->key, c->device_path, strerror(errno));
		c->open_tries = 0;
		drop_loopback(d, c);
		return false;
	}
	c->open_tries = 0;
	if (c->held < 0 && !make_held(c))
		say("%s: no held frame: %s", c->key, strerror(errno));
	char *black = black_frame(c->frame_size);
	if (black && write(c->device, black, c->frame_size) < 0 && errno != EAGAIN)
		say("%s: first frame: %s", c->key, strerror(errno));
	free(black);
	say("%s: \"%s\" on %s (%ux%u)", c->key, c->label, c->device_path, c->width, c->height);
	reconcile(d, c);
	return true;
}

static void make_camera_loopback(struct daemon *d, struct camera *c)
{
	char label[LABEL_SIZE];
	int number = take_leftover(d, c->key, label, sizeof(label));
	if (number >= 0) {
		c->number = number;
		memcpy(c->label, label, sizeof(c->label));
		memcpy(c->shown_name, label, sizeof(c->shown_name));
		if (open_loopback(d, c)) {
			write_records(d);
			return;
		}
	}
	make_label(d, c);
	c->number = make_loopback(c->label);
	if (c->number < 0) {
		if ((errno == ENOENT || errno == EACCES) && ++c->open_tries < MOST_OPEN_TRIES)
			retry_later(c, RETRY_MS);
		else
			say("%s: no loopback device: %s", c->key, strerror(errno));
		return;
	}
	write_records(d);
	open_loopback(d, c);
}

void retry_camera(struct daemon *d, struct camera *c)
{
	c->retry_armed = false;
	if (!c->present) {
		settle_camera(d, c);
		return;
	}
	if (c->number < 0)
		make_camera_loopback(d, c);
	else if (c->device < 0)
		open_loopback(d, c);
}

void retry_pending(struct daemon *d)
{
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (c->used && c->present && c->number >= 0 && c->device < 0 && c->open_tries > 0)
			open_loopback(d, c);
	}
}

static double fastest(int fd, uint32_t format, unsigned width, unsigned height)
{
	double best = 0;
	for (struct v4l2_frmivalenum interval = { .pixel_format = format, .width = width, .height = height };
	     ioctl(fd, VIDIOC_ENUM_FRAMEINTERVALS, &interval) == 0; interval.index++) {
		bool discrete = interval.type == V4L2_FRMIVAL_TYPE_DISCRETE;
		struct v4l2_fract step = discrete ? interval.discrete : interval.stepwise.min;
		if (step.numerator && (double)step.denominator / step.numerator > best)
			best = (double)step.denominator / step.numerator;
		if (!discrete)
			break;
	}
	return best;
}

static bool offers_format(int fd, uint32_t format)
{
	for (struct v4l2_fmtdesc description = { .type = V4L2_BUF_TYPE_VIDEO_CAPTURE };
	     ioctl(fd, VIDIOC_ENUM_FMT, &description) == 0; description.index++)
		if (description.pixelformat == format)
			return true;
	return false;
}

static bool better(const struct mode *a, const struct mode *b)
{
	unsigned long area_a = (unsigned long)a->width * a->height, area_b = (unsigned long)b->width * b->height;
	bool quick_a = a->fps >= LEAST_FPS, quick_b = b->fps >= LEAST_FPS;
	if (quick_a != quick_b)
		return quick_a;
	if (!quick_a && a->fps != b->fps)
		return a->fps > b->fps;
	if (area_a != area_b)
		return area_a > area_b;
	return a->rank < b->rank;
}

static void pick_size(const char *node, unsigned *width, unsigned *height)
{
	*width = CAMERA_WIDTH;
	*height = CAMERA_HEIGHT;
	int fd = open(node, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
	if (fd < 0)
		return;
	struct mode best = { 0 };
	bool found = false;
	for (int rank = 0; rank < (int)(sizeof(usable_formats) / sizeof(*usable_formats)); rank++) {
		uint32_t format = usable_formats[rank];
		if (!offers_format(fd, format))
			continue;
		for (struct v4l2_frmsizeenum size = { .pixel_format = format };
		     ioctl(fd, VIDIOC_ENUM_FRAMESIZES, &size) == 0; size.index++) {
			bool discrete = size.type == V4L2_FRMSIZE_TYPE_DISCRETE;
			struct mode mode = { .rank = rank };
			if (discrete) {
				mode.width = size.discrete.width;
				mode.height = size.discrete.height;
			} else {
				mode.width = size.stepwise.max_width < CAMERA_WIDTH ? size.stepwise.max_width : CAMERA_WIDTH;
				mode.height = size.stepwise.max_height < CAMERA_HEIGHT ? size.stepwise.max_height : CAMERA_HEIGHT;
			}
			mode.width &= ~1u;
			if (mode.width >= 2 && mode.height >= 2 && mode.width <= CAMERA_WIDTH && mode.height <= CAMERA_HEIGHT) {
				mode.fps = fastest(fd, format, mode.width, mode.height);
				if (!found || better(&mode, &best)) {
					best = mode;
					found = true;
				}
			}
			if (!discrete)
				break;
		}
	}
	close(fd);
	if (found) {
		*width = best.width;
		*height = best.height;
	}
}

static void make_preview_folder(struct daemon *d, struct camera *c)
{
	c->id = ++d->next_id;
	snprintf(c->preview_folder, sizeof(c->preview_folder), "%s/%u", d->preview_dir, c->id);
	snprintf(c->preview_path, sizeof(c->preview_path), "%s/socket", c->preview_folder);
	if ((mkdir(c->preview_folder, 0700) < 0 && errno != EEXIST) || chmod(c->preview_folder, 0700) < 0) {
		say("%s: preview folder: %s", c->key, strerror(errno));
		c->preview_folder[0] = c->preview_path[0] = '\0';
		return;
	}
	allow_preview(d, c);
}

static void free_camera(struct camera *c)
{
	int fds[] = { c->grace, c->deadline, c->restart, c->fill, c->retry, c->device, c->held };
	for (size_t i = 0; i < sizeof(fds) / sizeof(*fds); i++)
		if (fds[i] >= 0)
			close(fds[i]);
	if (c->held_frame)
		munmap(c->held_frame, c->held_size);
	free(c->black);
	if (c->preview_folder[0]) {
		unlink(c->preview_path);
		rmdir(c->preview_folder);
	}
	*c = (struct camera){ .used = false };
}

struct camera *add_camera(struct daemon *d, enum kind kind, const char *key, const char *name, const char *node,
			  const char *syspath)
{
	struct camera *c = find_camera(d, key);
	if (c) {
		c->seen = true;
		snprintf(c->node, sizeof(c->node), "%s", node);
		snprintf(c->syspath, sizeof(c->syspath), "%s", syspath);
		rename_camera(d, c, name);
		if (!c->present) {
			c->present = true;
			say("%s is back", key);
			if (c->retry_armed) {
				set_timer(c->retry, 0, 0);
				c->retry_armed = false;
			}
			set_timer(c->restart, 0, 0);
			c->w.resting = false;
			c->backoff_ms = RESTART_DELAY_MS;
			c->failed = false;
			c->open_tries = 0;
			if (c->number < 0)
				make_camera_loopback(d, c);
			else if (c->device < 0)
				open_loopback(d, c);
			else
				reconcile(d, c);
		}
		return c;
	}
	for (int i = 0; i < MOST_CAMERAS && !c; i++)
		if (!d->cameras[i].used)
			c = &d->cameras[i];
	if (!c) {
		say("too many cameras: %s left out", key);
		return NULL;
	}
	*c = (struct camera){
		.used = true,
		.present = true,
		.seen = true,
		.kind = kind,
		.number = -1,
		.device = -1,
		.held = -1,
		.grace = -1,
		.deadline = -1,
		.restart = -1,
		.fill = -1,
		.retry = -1,
		.backoff_ms = RESTART_DELAY_MS,
		.w = { .said = -1, .gate = -1, .feed = -1 },
	};
	snprintf(c->key, sizeof(c->key), "%s", key);
	camera_name(c->name, sizeof(c->name), kind, name);
	if (!c->name[0])
		snprintf(c->name, sizeof(c->name), "%s", kind == USB ? USB_NAME : BUILTIN_NAME);
	snprintf(c->node, sizeof(c->node), "%s", node);
	snprintf(c->syspath, sizeof(c->syspath), "%s", syspath);
	c->grace = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	c->deadline = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	c->restart = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	c->fill = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	c->retry = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC | TFD_NONBLOCK);
	if (c->grace < 0 || c->deadline < 0 || c->restart < 0 || c->fill < 0 || c->retry < 0) {
		say("%s: timers: %s", key, strerror(errno));
		free_camera(c);
		return NULL;
	}
	if (kind == USB)
		pick_size(node, &c->width, &c->height);
	else {
		c->width = CAMERA_WIDTH;
		c->height = CAMERA_HEIGHT;
	}
	c->frame_size = (size_t)c->width * c->height * 2;
	make_conf(d, c);
	make_preview_folder(d, c);
	say("found %s (%s, %s)", key, c->name, kind_name(kind));
	make_camera_loopback(d, c);
	return c;
}

void lose_camera(struct daemon *d, struct camera *c)
{
	if (!c->present)
		return;
	c->present = false;
	say("%s is gone", c->key);
	end_previews(d, c);
	stop_writer(c);
	reconcile(d, c);
	settle_camera(d, c);
}

void settle_camera(struct daemon *d, struct camera *c)
{
	if (!c->used || c->present || c->w.pid > 0 || c->previews > 0)
		return;
	if (c->device >= 0 && c->readers > 0)
		return;
	if (c->device >= 0) {
		close(c->device);
		c->device = -1;
		c->readers = 0;
		c->fill_interval = 0;
		set_timer(c->fill, 0, 0);
	}
	if (c->number >= 0) {
		if (remove_loopback(c->number) < 0 && errno == EBUSY) {
			if (!c->retry_armed)
				retry_later(c, REMOVE_RETRY_MS);
			return;
		}
		say("%s: removed %s", c->key, c->device_path);
		c->number = -1;
	}
	free_camera(c);
	write_records(d);
}

static bool builtin_key(char *key, size_t size)
{
	DIR *dir = opendir("/sys/class/video4linux");
	if (!dir)
		return false;
	char best[KEY_SIZE - sizeof(ACPI_PREFIX) + 1] = "";
	struct dirent *entry;
	while ((entry = readdir(dir))) {
		if (strncmp(entry->d_name, "v4l-subdev", 10) != 0)
			continue;
		char device_link[DIR_SIZE + 64], target[PATH_MAX];
		snprintf(device_link, sizeof(device_link), "/sys/class/video4linux/%s/device", entry->d_name);
		if (!realpath(device_link, target))
			continue;
		const char *base = strrchr(target, '/');
		base = base ? base + 1 : target;
		if (strncmp(base, "i2c-", 4) != 0)
			continue;
		const char *acpi = base + 4;
		if (!strchr(acpi, ':') || strchr(acpi, '-') || strlen(acpi) >= sizeof(best))
			continue;
		if (!best[0] || strcmp(acpi, best) < 0)
			snprintf(best, sizeof(best), "%s", acpi);
	}
	closedir(dir);
	if (!best[0])
		return false;
	snprintf(key, size, ACPI_PREFIX "%s", best);
	return true;
}

static bool captures(const char *node, bool *colour)
{
	*colour = false;
	int fd = open(node, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
	if (fd < 0)
		return false;
	struct v4l2_capability capability;
	bool capture = false;
	if (ioctl(fd, VIDIOC_QUERYCAP, &capability) == 0) {
		uint32_t caps = capability.capabilities & V4L2_CAP_DEVICE_CAPS ? capability.device_caps
										 : capability.capabilities;
		capture = caps & V4L2_CAP_VIDEO_CAPTURE;
	}
	for (size_t i = 0; capture && !*colour && i < sizeof(usable_formats) / sizeof(*usable_formats); i++)
		*colour = offers_format(fd, usable_formats[i]);
	close(fd);
	return capture;
}

static void copy_attribute(struct udev_device *device, const char *name, char *out, size_t size)
{
	const char *value = udev_device_get_sysattr_value(device, name);
	clean_text(out, size, value ? value : "");
}

static bool first_node(const struct found *a, const struct found *b)
{
	if (a->colour != b->colour)
		return a->colour;
	if (a->interface != b->interface)
		return a->interface < b->interface;
	if (a->index != b->index)
		return a->index < b->index;
	return strcmp(a->node, b->node) < 0;
}

static void consider(struct udev_device *device, struct found *found, int *count)
{
	const char *node = udev_device_get_devnode(device);
	const char *sysname = udev_device_get_sysname(device);
	const char *devpath = udev_device_get_devpath(device);
	if (!node || !sysname || !devpath || strncmp(sysname, "video", 5) != 0 || strstr(devpath, "/virtual/"))
		return;
	struct udev_device *interface = udev_device_get_parent_with_subsystem_devtype(device, "usb", "usb_interface");
	const char *driver = interface ? udev_device_get_driver(interface) : NULL;
	struct udev_device *usb = udev_device_get_parent_with_subsystem_devtype(device, "usb", "usb_device");
	if (!driver || strcmp(driver, USB_CAMERA_DRIVER) != 0 || !usb || strlen(node) >= NODE_SIZE)
		return;
	const char *syspath = udev_device_get_syspath(usb);
	if (!syspath || strlen(syspath) >= SYSPATH_SIZE)
		return;
	struct found candidate = { 0 };
	if (!captures(node, &candidate.colour))
		return;
	const char *index_text = udev_device_get_sysattr_value(device, "index");
	const char *interface_text = udev_device_get_sysattr_value(interface, "bInterfaceNumber");
	const char *id_path = udev_device_get_property_value(device, "ID_PATH");
	candidate.index = index_text ? atoi(index_text) : 0;
	candidate.interface = interface_text ? (int)strtol(interface_text, NULL, 16) : 0;
	snprintf(candidate.node, sizeof(candidate.node), "%s", node);
	snprintf(candidate.syspath, sizeof(candidate.syspath), "%s", syspath);
	if (!id_path)
		id_path = udev_device_get_sysname(usb);
	clean_text(candidate.id_path, sizeof(candidate.id_path), id_path ? id_path : "");
	struct found *f = NULL;
	for (int i = 0; i < *count && !f; i++)
		if (strcmp(found[i].syspath, syspath) == 0)
			f = &found[i];
	if (f) {
		if (first_node(&candidate, f)) {
			f->index = candidate.index;
			f->interface = candidate.interface;
			f->colour = candidate.colour;
			snprintf(f->node, sizeof(f->node), "%s", candidate.node);
			snprintf(f->id_path, sizeof(f->id_path), "%s", candidate.id_path);
		}
		return;
	}
	if (*count == MOST_CAMERAS)
		return;
	f = &found[(*count)++];
	*f = candidate;
	const char *serial = udev_device_get_sysattr_value(usb, "serial");
	snprintf(f->serial, sizeof(f->serial), "%s", serial ? serial : "");
	copy_attribute(usb, "idVendor", f->vendor, sizeof(f->vendor));
	copy_attribute(usb, "idProduct", f->product, sizeof(f->product));
	copy_attribute(usb, "product", f->name, sizeof(f->name));
	if (!f->name[0]) {
		const char *model = udev_device_get_property_value(device, "ID_MODEL");
		clean_text(f->name, sizeof(f->name), model ? model : USB_NAME);
		for (char *p = f->name; *p; p++)
			if (*p == '_')
				*p = ' ';
	}
}

static bool plain_byte(unsigned char byte)
{
	return (byte >= 'a' && byte <= 'z') || (byte >= 'A' && byte <= 'Z') || (byte >= '0' && byte <= '9') ||
	       byte == '.' || byte == '_' || byte == '-';
}

static bool serial_key(const struct found *f, char *key, size_t size)
{
	size_t length = (size_t)snprintf(key, size, "usb:%s:%s:", f->vendor, f->product);
	for (const unsigned char *p = (const unsigned char *)f->serial; *p; p++) {
		if (length + 4 > size)
			return false;
		if (plain_byte(*p))
			key[length++] = (char)*p;
		else
			length += (size_t)snprintf(key + length, size - length, "%%%02X", *p);
	}
	key[length] = '\0';
	return true;
}

static void usb_key(struct daemon *d, const struct found *found, int count, int i, char *key, size_t size)
{
	const struct found *f = &found[i];
	bool shared = !f->serial[0];
	for (int j = 0; j < count && !shared; j++)
		shared = j != i && strcmp(found[j].vendor, f->vendor) == 0 && strcmp(found[j].product, f->product) == 0 &&
			 strcmp(found[j].serial, f->serial) == 0;
	if (!shared && !serial_key(f, key, size))
		shared = true;
	if (!shared) {
		const struct camera *known = find_camera(d, key);
		shared = known && known->present && strcmp(known->syspath, f->syspath) != 0;
	}
	if (shared)
		snprintf(key, size, "usb:%s:%s@%s", f->vendor, f->product, f->id_path);
}

static void scan_usb(struct daemon *d)
{
	if (!d->udev)
		return;
	struct udev_enumerate *enumerate = udev_enumerate_new(d->udev);
	if (!enumerate)
		return;
	static struct found found[MOST_CAMERAS];
	int count = 0;
	udev_enumerate_add_match_subsystem(enumerate, "video4linux");
	udev_enumerate_scan_devices(enumerate);
	struct udev_list_entry *entry;
	udev_list_entry_foreach(entry, udev_enumerate_get_list_entry(enumerate))
	{
		struct udev_device *device = udev_device_new_from_syspath(d->udev, udev_list_entry_get_name(entry));
		if (!device)
			continue;
		consider(device, found, &count);
		udev_device_unref(device);
	}
	udev_enumerate_unref(enumerate);
	for (int i = 0; i < count; i++) {
		struct camera *known = NULL;
		for (int k = 0; k < MOST_CAMERAS && !known; k++) {
			struct camera *c = &d->cameras[k];
			if (c->used && c->present && c->kind == USB && strcmp(c->syspath, found[i].syspath) == 0)
				known = c;
		}
		if (known) {
			known->seen = true;
			snprintf(known->node, sizeof(known->node), "%s", found[i].node);
			continue;
		}
		char key[KEY_SIZE];
		usb_key(d, found, count, i, key, sizeof(key));
		add_camera(d, USB, key, found[i].name, found[i].node, found[i].syspath);
	}
}

void scan_cameras(struct daemon *d)
{
	for (int i = 0; i < MOST_CAMERAS; i++)
		if (d->cameras[i].used && d->cameras[i].kind != LINK)
			d->cameras[i].seen = false;
	char key[KEY_SIZE];
	if (access("/sys/module/intel_ipu7", F_OK) == 0 && builtin_key(key, sizeof(key)))
		add_camera(d, BUILTIN, key, BUILTIN_NAME, "", "");
	scan_usb(d);
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (c->used && c->kind != LINK && c->present && !c->seen)
			lose_camera(d, c);
	}
}
