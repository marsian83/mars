#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>

#include "camerad.h"

#define FEED_LENGTH_SIZE 4
#define FEED_KEY_LENGTH_SIZE 2
#define FEED_INBOX_START (64 << 10)
#define FEED_INBOX_KEEP (1 << 20)
#define MOST_FEED_UNSENT (64 << 10)
#define MOST_FEED_MESSAGE (16 << 20)
#define OFFER_SIZE (KEY_SIZE + NAME_SIZE + 256)

enum feed_type { FEED_OFFER = 1, FEED_GONE = 2, FEED_FRAME = 4, FEED_WANT = 5, FEED_KEYFRAME = 6 };

static void queue_feed(struct daemon *d, const void *data, size_t length)
{
	if (d->feed_broken || !length)
		return;
	if (d->feed_out_length + length > MOST_FEED_UNSENT) {
		say("feed: the link daemon isn't reading");
		d->feed_broken = true;
		return;
	}
	if (d->feed_out_length + length > d->feed_out_size) {
		size_t size = d->feed_out_size ? d->feed_out_size : LINE_SIZE;
		while (size < d->feed_out_length + length)
			size *= 2;
		char *out = realloc(d->feed_out, size);
		if (!out) {
			d->feed_broken = true;
			return;
		}
		d->feed_out = out;
		d->feed_out_size = size;
	}
	memcpy(d->feed_out + d->feed_out_length, data, length);
	d->feed_out_length += length;
}

static void send_feed(struct daemon *d, enum feed_type type, const void *payload, size_t length)
{
	if (d->feed < 0 || d->feed_broken)
		return;
	uint32_t size = (uint32_t)length + 1;
	uint8_t header[FEED_LENGTH_SIZE + 1] = { size, size >> 8, size >> 16, size >> 24, type };
	size_t done = 0;
	if (!d->feed_out_length) {
		struct iovec parts[] = { { header, sizeof(header) }, { (void *)payload, length } };
		struct msghdr message = { .msg_iov = parts, .msg_iovlen = 2 };
		ssize_t sent = sendmsg(d->feed, &message, MSG_NOSIGNAL | MSG_DONTWAIT);
		if (sent < 0 && errno != EAGAIN && errno != EINTR) {
			d->feed_broken = true;
			return;
		}
		done = sent > 0 ? (size_t)sent : 0;
	}
	if (done < sizeof(header)) {
		queue_feed(d, header + done, sizeof(header) - done);
		done = sizeof(header);
	}
	queue_feed(d, (const char *)payload + (done - sizeof(header)), length - (done - sizeof(header)));
}

void flush_feed(struct daemon *d)
{
	size_t done = 0;
	while (done < d->feed_out_length) {
		ssize_t sent = send(d->feed, d->feed_out + done, d->feed_out_length - done, MSG_NOSIGNAL | MSG_DONTWAIT);
		if (sent < 0 && errno == EINTR)
			continue;
		if (sent < 0 && errno == EAGAIN)
			break;
		if (sent <= 0) {
			d->feed_broken = true;
			return;
		}
		done += (size_t)sent;
	}
	memmove(d->feed_out, d->feed_out + done, d->feed_out_length - done);
	d->feed_out_length -= done;
}

void send_want(struct daemon *d, bool on, const char *key)
{
	char payload[KEY_SIZE + 1];
	size_t length = strlen(key);
	payload[0] = on;
	memcpy(payload + 1, key, length);
	send_feed(d, FEED_WANT, payload, length + 1);
}

void send_keyframe(struct daemon *d, const char *key)
{
	send_feed(d, FEED_KEYFRAME, key, strlen(key));
}

static void on_offer(struct daemon *d, const char *text, size_t length)
{
	char offer[OFFER_SIZE];
	if (length >= sizeof(offer))
		length = sizeof(offer) - 1;
	memcpy(offer, text, length);
	offer[length] = '\0';
	size_t key_length = strcspn(offer, "\t");
	if (!offer[key_length] || key_length + strlen(LINK_PREFIX) >= KEY_SIZE)
		return;
	offer[key_length] = '\0';
	char *name = offer + key_length + 1;
	name[strcspn(name, "\t")] = '\0';
	if (!clean_key(offer))
		return;
	char key[KEY_SIZE];
	snprintf(key, sizeof(key), LINK_PREFIX "%s", offer);
	const struct camera *found = find_camera(d, key);
	bool known = found != NULL;
	if (!known || !found->present) {
		int links = 0;
		for (int i = 0; i < MOST_CAMERAS; i++)
			links += d->cameras[i].used && d->cameras[i].present && d->cameras[i].kind == LINK;
		if (links >= MOST_LINKS) {
			say("feed: already %d linked cameras, another left out", links);
			return;
		}
	}
	if (add_camera(d, LINK, key, name[0] ? name : LINK_NAME, "", "") && !known)
		prune_confs(d);
}

static void on_gone(struct daemon *d, const char *text, size_t length)
{
	char key[KEY_SIZE];
	if (length + strlen(LINK_PREFIX) >= sizeof(key))
		return;
	snprintf(key, sizeof(key), LINK_PREFIX "%.*s", (int)length, text);
	struct camera *c = find_camera(d, key);
	if (c && c->kind == LINK)
		lose_camera(d, c);
}

static void on_unit(struct daemon *d, const uint8_t *payload, size_t length)
{
	if (length < FEED_KEY_LENGTH_SIZE)
		return;
	size_t key_length = payload[0] | (size_t)payload[1] << 8;
	size_t skip = FEED_KEY_LENGTH_SIZE + key_length;
	if (length <= skip + CAMERA_AU_HEADER_SIZE || key_length + strlen(LINK_PREFIX) >= KEY_SIZE)
		return;
	char key[KEY_SIZE];
	snprintf(key, sizeof(key), LINK_PREFIX "%.*s", (int)key_length, (const char *)payload + FEED_KEY_LENGTH_SIZE);
	struct camera *c = find_camera(d, key);
	if (!c || c->kind != LINK || !c->want_on)
		return;
	forward_unit(d, c, payload + skip, length - skip);
}

static void on_feed_message(struct daemon *d, uint8_t type, const uint8_t *payload, size_t length)
{
	switch (type) {
	case FEED_OFFER:
		on_offer(d, (const char *)payload, length);
		break;
	case FEED_GONE:
		on_gone(d, (const char *)payload, length);
		break;
	case FEED_FRAME:
		on_unit(d, payload, length);
		break;
	default:
		break;
	}
}

static void drop_feed(struct daemon *d)
{
	if (d->feed < 0)
		return;
	close(d->feed);
	d->feed = -1;
	d->feed_broken = false;
	d->inbox_length = 0;
	free(d->feed_out);
	d->feed_out = NULL;
	d->feed_out_length = d->feed_out_size = 0;
	say("feed: the link daemon left");
	for (int i = 0; i < MOST_CAMERAS; i++) {
		struct camera *c = &d->cameras[i];
		if (!c->used || c->kind != LINK)
			continue;
		c->want_on = false;
		lose_camera(d, c);
	}
}

void on_feed_arrived(struct daemon *d)
{
	int fd = accept4(d->feed_listener, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
	if (fd < 0)
		return;
	uid_t uid;
	pid_t pid;
	if (!peer_allowed(fd, &uid, &pid)) {
		close(fd);
		return;
	}
	drop_feed(d);
	d->feed = fd;
	d->feed_uid = uid;
	say("feed: the link daemon is here (uid %u)", (unsigned)uid);
}

static bool make_room(struct daemon *d, size_t size)
{
	if (size <= d->inbox_size)
		return true;
	char *inbox = realloc(d->inbox, size);
	if (!inbox)
		return false;
	d->inbox = inbox;
	d->inbox_size = size;
	return true;
}

void drop_broken_feed(struct daemon *d)
{
	if (d->feed_broken)
		drop_feed(d);
}

static void shrink_inbox(struct daemon *d)
{
	if (d->inbox_size <= FEED_INBOX_KEEP || d->inbox_length > FEED_INBOX_START)
		return;
	char *inbox = realloc(d->inbox, FEED_INBOX_START);
	if (!inbox)
		return;
	d->inbox = inbox;
	d->inbox_size = FEED_INBOX_START;
}

void on_feed(struct daemon *d)
{
	size_t wanted_size = d->inbox_size ? d->inbox_size : FEED_INBOX_START;
	if (d->inbox_length >= FEED_LENGTH_SIZE) {
		const uint8_t *head = (const uint8_t *)d->inbox;
		size_t length = head[0] | head[1] << 8 | head[2] << 16 | (size_t)head[3] << 24;
		if (length == 0 || length > MOST_FEED_MESSAGE) {
			drop_feed(d);
			return;
		}
		if (FEED_LENGTH_SIZE + length > wanted_size)
			wanted_size = FEED_LENGTH_SIZE + length;
	}
	if (!make_room(d, wanted_size)) {
		drop_feed(d);
		return;
	}
	ssize_t got = recv(d->feed, d->inbox + d->inbox_length, d->inbox_size - d->inbox_length, MSG_DONTWAIT);
	if (got == 0 || (got < 0 && errno != EAGAIN && errno != EINTR)) {
		drop_feed(d);
		return;
	}
	if (got < 0)
		return;
	d->inbox_length += (size_t)got;
	size_t used = 0;
	while (d->inbox_length - used >= FEED_LENGTH_SIZE) {
		const uint8_t *head = (const uint8_t *)d->inbox + used;
		size_t length = head[0] | head[1] << 8 | head[2] << 16 | (size_t)head[3] << 24;
		if (length == 0 || length > MOST_FEED_MESSAGE) {
			drop_feed(d);
			return;
		}
		if (d->inbox_length - used < FEED_LENGTH_SIZE + length)
			break;
		on_feed_message(d, head[FEED_LENGTH_SIZE], head + FEED_LENGTH_SIZE + 1, length - 1);
		if (d->feed < 0)
			return;
		used += FEED_LENGTH_SIZE + length;
	}
	memmove(d->inbox, d->inbox + used, d->inbox_length - used);
	d->inbox_length -= used;
	shrink_inbox(d);
}
