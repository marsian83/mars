#include "faces.h"

#include <dlfcn.h>
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#include <onnxruntime_c_api.h>

#define RUNTIME_LIBRARY "libonnxruntime.so.1"
#define RUNTIME_API 17
#define MODEL_MOST_BYTES (16 << 20)
#define MODEL_SIDE 640
#define INPUT_SIDE_LEAST 128
#define TWO_BYTE_VARINT_MOST 16383
#define SCORE_LEAST 0.6
#define OVERLAP_MOST 0.3
#define CANDIDATES_MOST 64
#define CHANNELS 3
#define BOX_NUMBERS 4
#define FIELD_GRAPH 7
#define FIELD_GRAPH_INPUT 11
#define FIELD_VALUE_NAME 1
#define FIELD_VALUE_TYPE 2
#define FIELD_TENSOR_TYPE 1
#define FIELD_TENSOR_SHAPE 2
#define FIELD_SHAPE_DIM 1
#define FIELD_DIM_VALUE 1
#define WIRE_VARINT 0
#define WIRE_FIXED64 1
#define WIRE_BYTES 2
#define WIRE_FIXED32 5
#define DIM_HEIGHT 2
#define DIM_WIDTH 3
#define DIMS 4

static const char *const input_name = "input";
static const char *const output_names[] = {
	"cls_8", "cls_16", "cls_32", "obj_8", "obj_16", "obj_32", "bbox_8", "bbox_16", "bbox_32",
};
static const int strides[FACES_LEVELS] = { 8, 16, 32 };

struct faces {
	const OrtApi *api;
	OrtEnv *env;
	OrtSession *session;
	OrtMemoryInfo *memory;
	OrtValue *input_value;
	int width;
	int height;
	int input_width;
	int input_height;
	float *input;
};

struct field {
	unsigned number;
	unsigned wire;
	unsigned char *start;
	size_t length;
	uint64_t value;
};

static bool read_varint(unsigned char **at, const unsigned char *end, uint64_t *value)
{
	uint64_t read = 0;
	for (int shift = 0; shift < 64 && *at < end; shift += 7) {
		unsigned char byte = *(*at)++;
		read |= (uint64_t)(byte & 0x7f) << shift;
		if (!(byte & 0x80)) {
			*value = read;
			return true;
		}
	}
	return false;
}

static bool next_field(unsigned char **at, const unsigned char *end, struct field *field)
{
	uint64_t key;
	if (!read_varint(at, end, &key))
		return false;
	field->number = (unsigned)(key >> 3);
	field->wire = (unsigned)(key & 7);
	field->start = *at;
	uint64_t length;
	switch (field->wire) {
	case WIRE_VARINT:
		if (!read_varint(at, end, &field->value))
			return false;
		field->length = (size_t)(*at - field->start);
		return true;
	case WIRE_FIXED64:
		length = 8;
		break;
	case WIRE_FIXED32:
		length = 4;
		break;
	case WIRE_BYTES:
		if (!read_varint(at, end, &length))
			return false;
		field->start = *at;
		break;
	default:
		return false;
	}
	if (length > (uint64_t)(end - *at))
		return false;
	field->length = (size_t)length;
	*at += length;
	return true;
}

static bool first_bytes_field(unsigned char *start, size_t length, unsigned number, struct field *found)
{
	unsigned char *at = start;
	struct field field;
	while (at < start + length && next_field(&at, start + length, &field))
		if (field.number == number && field.wire == WIRE_BYTES) {
			*found = field;
			return true;
		}
	return false;
}

static bool named(const struct field *value_info, const char *name)
{
	struct field field;
	return first_bytes_field(value_info->start, value_info->length, FIELD_VALUE_NAME, &field) &&
	       field.length == strlen(name) && memcmp(field.start, name, field.length) == 0;
}

static bool find_input_shape(unsigned char *model, size_t size, struct field *shape)
{
	struct field graph, field, type, tensor;
	if (!first_bytes_field(model, size, FIELD_GRAPH, &graph))
		return false;
	unsigned char *at = graph.start, *end = graph.start + graph.length;
	while (at < end && next_field(&at, end, &field)) {
		if (field.number != FIELD_GRAPH_INPUT || field.wire != WIRE_BYTES || !named(&field, input_name))
			continue;
		return first_bytes_field(field.start, field.length, FIELD_VALUE_TYPE, &type) &&
		       first_bytes_field(type.start, type.length, FIELD_TENSOR_TYPE, &tensor) &&
		       first_bytes_field(tensor.start, tensor.length, FIELD_TENSOR_SHAPE, shape);
	}
	return false;
}

static bool rewrite_dim(const struct field *dim, uint64_t was, uint64_t now)
{
	unsigned char *at = dim->start, *end = dim->start + dim->length;
	struct field field;
	while (at < end && next_field(&at, end, &field)) {
		if (field.number != FIELD_DIM_VALUE || field.wire != WIRE_VARINT)
			continue;
		if (field.value != was || field.length != 2 || now < 0x80 || now > TWO_BYTE_VARINT_MOST)
			return false;
		field.start[0] = (unsigned char)(0x80 | (now & 0x7f));
		field.start[1] = (unsigned char)(now >> 7);
		return true;
	}
	return false;
}

bool faces_reshape_model(unsigned char *model, size_t size, int input_height, int input_width)
{
	struct field shape, dims[DIMS];
	if (!find_input_shape(model, size, &shape))
		return false;
	int count = 0;
	unsigned char *at = shape.start, *end = shape.start + shape.length;
	struct field field;
	while (at < end && next_field(&at, end, &field))
		if (field.number == FIELD_SHAPE_DIM && field.wire == WIRE_BYTES) {
			if (count == DIMS)
				return false;
			dims[count++] = field;
		}
	return count == DIMS && rewrite_dim(&dims[DIM_HEIGHT], MODEL_SIDE, (uint64_t)input_height) &&
	       rewrite_dim(&dims[DIM_WIDTH], MODEL_SIDE, (uint64_t)input_width);
}

int faces_input_side(int side)
{
	return (side + FACES_ALIGN - 1) / FACES_ALIGN * FACES_ALIGN;
}

static double overlap(const struct face *a, const struct face *b)
{
	double left = fmax(a->x, b->x), right = fmin(a->x + a->width, b->x + b->width);
	double top = fmax(a->y, b->y), bottom = fmin(a->y + a->height, b->y + b->height);
	if (right <= left || bottom <= top)
		return 0;
	double shared = (right - left) * (bottom - top);
	return shared / (a->width * a->height + b->width * b->height - shared);
}

static int by_score(const void *a, const void *b)
{
	double left = ((const struct face *)a)->score, right = ((const struct face *)b)->score;
	return left < right ? 1 : left > right ? -1 : 0;
}

static void keep_candidate(struct face *candidates, int *count, struct face face)
{
	if (*count < CANDIDATES_MOST) {
		candidates[(*count)++] = face;
		return;
	}
	int weakest = 0;
	for (int i = 1; i < *count; i++)
		if (candidates[i].score < candidates[weakest].score)
			weakest = i;
	if (face.score > candidates[weakest].score)
		candidates[weakest] = face;
}

static double unit(double value)
{
	return value < 0 ? 0 : value > 1 ? 1 : value;
}

int faces_decode(const struct face_maps *maps, int input_width, int input_height, int width, int height,
		 struct face *found, int most)
{
	struct face candidates[CANDIDATES_MOST];
	int count = 0;
	for (int level = 0; level < FACES_LEVELS; level++) {
		int stride = strides[level], columns = input_width / stride, rows = input_height / stride;
		for (int row = 0; row < rows; row++)
			for (int column = 0; column < columns; column++) {
				int at = row * columns + column;
				double score = sqrt(unit(maps->score[level][at]) * unit(maps->object[level][at]));
				if (score < SCORE_LEAST)
					continue;
				const float *box = maps->box[level] + (size_t)at * BOX_NUMBERS;
				double face_width = exp(box[2]) * stride, face_height = exp(box[3]) * stride;
				double centre_x = (column + box[0]) * stride, centre_y = (row + box[1]) * stride;
				keep_candidate(candidates, &count,
					       (struct face){ .x = centre_x - face_width / 2, .y = centre_y - face_height / 2,
							      .width = face_width, .height = face_height, .score = score });
			}
	}
	qsort(candidates, (size_t)count, sizeof(candidates[0]), by_score);
	int kept = 0;
	for (int i = 0; i < count && kept < most; i++) {
		bool repeated = false;
		for (int k = 0; k < kept && !repeated; k++)
			repeated = overlap(&candidates[i], &found[k]) > OVERLAP_MOST;
		if (!repeated)
			found[kept++] = candidates[i];
	}
	for (int i = 0; i < kept; i++) {
		double left = unit(found[i].x / width), top = unit(found[i].y / height);
		double right = unit((found[i].x + found[i].width) / width), bottom = unit((found[i].y + found[i].height) / height);
		found[i] = (struct face){ .x = left, .y = top, .width = right - left, .height = bottom - top, .score = found[i].score };
	}
	return kept;
}

static bool said_no(struct faces *f, OrtStatus *status, char *why, size_t why_size)
{
	if (!status)
		return false;
	if (why)
		snprintf(why, why_size, "onnxruntime: %s", f->api->GetErrorMessage(status));
	f->api->ReleaseStatus(status);
	return true;
}

static unsigned char *read_model(const char *path, size_t *size, char *why, size_t why_size)
{
	FILE *file = fopen(path, "rbe");
	if (!file) {
		snprintf(why, why_size, "%s: %m", path);
		return NULL;
	}
	struct stat facts;
	unsigned char *model = NULL;
	if (fstat(fileno(file), &facts) == 0 && facts.st_size > 0 && facts.st_size <= MODEL_MOST_BYTES) {
		*size = (size_t)facts.st_size;
		model = malloc(*size);
		if (model && fread(model, 1, *size, file) != *size) {
			free(model);
			model = NULL;
		}
	}
	fclose(file);
	if (!model)
		snprintf(why, why_size, "%s: can't be read", path);
	return model;
}

static pthread_once_t runtime_once = PTHREAD_ONCE_INIT;
static const OrtApi *runtime_api;
static char runtime_why[256];

static void load_runtime(void)
{
	void *library = dlopen(RUNTIME_LIBRARY, RTLD_NOW | RTLD_LOCAL);
	if (!library) {
		snprintf(runtime_why, sizeof(runtime_why), "%s", dlerror());
		return;
	}
	const OrtApiBase *(*api_base)(void) = (const OrtApiBase *(*)(void))dlsym(library, "OrtGetApiBase");
	if (!api_base) {
		snprintf(runtime_why, sizeof(runtime_why), "%s", dlerror());
		dlclose(library);
		return;
	}
	runtime_api = api_base()->GetApi(RUNTIME_API);
	if (!runtime_api) {
		snprintf(runtime_why, sizeof(runtime_why), "%s is older than this program needs", RUNTIME_LIBRARY);
		dlclose(library);
	}
}

static bool open_runtime(struct faces *f, char *why, size_t why_size)
{
	pthread_once(&runtime_once, load_runtime);
	f->api = runtime_api;
	if (!f->api)
		snprintf(why, why_size, "%s", runtime_why);
	return f->api != NULL;
}

static bool open_session(struct faces *f, const unsigned char *model, size_t size, char *why, size_t why_size)
{
	const OrtApi *api = f->api;
	OrtSessionOptions *options = NULL;
	bool opened = !said_no(f, api->CreateEnv(ORT_LOGGING_LEVEL_ERROR, "mars-camera", &f->env), why, why_size) &&
		      !said_no(f, api->CreateSessionOptions(&options), why, why_size) &&
		      !said_no(f, api->SetIntraOpNumThreads(options, 1), why, why_size) &&
		      !said_no(f, api->SetInterOpNumThreads(options, 1), why, why_size) &&
		      !said_no(f, api->SetSessionExecutionMode(options, ORT_SEQUENTIAL), why, why_size) &&
		      !said_no(f, api->SetSessionGraphOptimizationLevel(options, ORT_ENABLE_ALL), why, why_size) &&
		      !said_no(f, api->AddSessionConfigEntry(options, "session.intra_op.allow_spinning", "0"), why, why_size) &&
		      !said_no(f, api->CreateSessionFromArray(f->env, model, size, options, &f->session), why, why_size) &&
		      !said_no(f, api->CreateCpuMemoryInfo(OrtDeviceAllocator, OrtMemTypeDefault, &f->memory), why, why_size);
	const int64_t shape[DIMS] = { 1, CHANNELS, f->input_height, f->input_width };
	size_t bytes = (size_t)CHANNELS * (size_t)f->input_width * (size_t)f->input_height * sizeof(float);
	opened = opened && !said_no(f, api->CreateTensorWithDataAsOrtValue(f->memory, f->input, bytes, shape, DIMS,
								     ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &f->input_value),
				    why, why_size);
	if (options)
		api->ReleaseSessionOptions(options);
	return opened;
}

struct faces *faces_open(const char *model_path, int width, int height, char *why, size_t why_size)
{
	int input_width = faces_input_side(width), input_height = faces_input_side(height);
	if (width <= 0 || height <= 0 || input_width < INPUT_SIDE_LEAST || input_height < INPUT_SIDE_LEAST ||
	    input_width > MODEL_SIDE || input_height > MODEL_SIDE) {
		snprintf(why, why_size, "a %dx%d picture can't be searched for faces", width, height);
		return NULL;
	}
	size_t size = 0;
	unsigned char *model = read_model(model_path, &size, why, why_size);
	if (!model)
		return NULL;
	struct faces *f = calloc(1, sizeof(*f));
	bool opened = false;
	if (f && !faces_reshape_model(model, size, input_height, input_width)) {
		snprintf(why, why_size, "%s isn't the face finder this program reads", model_path);
	} else if (f) {
		*f = (struct faces){ .width = width, .height = height, .input_width = input_width, .input_height = input_height };
		f->input = calloc((size_t)CHANNELS * (size_t)input_width * (size_t)input_height, sizeof(float));
		opened = f->input && open_runtime(f, why, why_size) && open_session(f, model, size, why, why_size);
	}
	free(model);
	if (!opened) {
		faces_close(f);
		return NULL;
	}
	return f;
}

static float clamp_byte(float value)
{
	return value < 0 ? 0 : value > 255 ? 255 : truncf(value);
}

static void fill_input(struct faces *f, const struct nv12 *picture)
{
	size_t plane = (size_t)f->input_width * (size_t)f->input_height;
	float *blue = f->input, *green = blue + plane, *red = green + plane;
	for (int y = 0; y < f->height; y++) {
		const uint8_t *luma = picture->y + (size_t)y * (size_t)picture->stride_y;
		const uint8_t *chroma = picture->uv + (size_t)(y / 2) * (size_t)picture->stride_uv;
		size_t row = (size_t)y * (size_t)f->input_width;
		for (int x = 0; x < f->width; x++) {
			float c = 1.164f * (float)(luma[x] - 16), d = (float)(chroma[x & ~1] - 128);
			float e = (float)(chroma[(x & ~1) + 1] - 128);
			blue[row + (size_t)x] = clamp_byte(c + 2.017f * d);
			green[row + (size_t)x] = clamp_byte(c - 0.392f * d - 0.813f * e);
			red[row + (size_t)x] = clamp_byte(c + 1.596f * e);
		}
	}
}

static bool level_size_right(struct faces *f, OrtValue *value, size_t wanted, char *why, size_t why_size)
{
	OrtTensorTypeAndShapeInfo *info = NULL;
	size_t count = 0;
	if (said_no(f, f->api->GetTensorTypeAndShape(value, &info), why, why_size))
		return false;
	bool right = !said_no(f, f->api->GetTensorShapeElementCount(info, &count), why, why_size);
	f->api->ReleaseTensorTypeAndShapeInfo(info);
	if (right && count != wanted) {
		snprintf(why, why_size, "the face finder answered %zu numbers where %zu were expected", count, wanted);
		right = false;
	}
	return right;
}

static bool read_maps(struct faces *f, OrtValue **outputs, struct face_maps *maps, char *why, size_t why_size)
{
	const float **slots[] = {
		&maps->score[0], &maps->score[1], &maps->score[2], &maps->object[0], &maps->object[1],
		&maps->object[2], &maps->box[0], &maps->box[1], &maps->box[2],
	};
	for (size_t i = 0; i < sizeof(slots) / sizeof(slots[0]); i++) {
		int stride = strides[i % FACES_LEVELS];
		size_t cells = (size_t)(f->input_width / stride) * (size_t)(f->input_height / stride);
		size_t wanted = i / FACES_LEVELS == 2 ? cells * BOX_NUMBERS : cells;
		void *data = NULL;
		if (!level_size_right(f, outputs[i], wanted, why, why_size) ||
		    said_no(f, f->api->GetTensorMutableData(outputs[i], &data), why, why_size))
			return false;
		*slots[i] = data;
	}
	return true;
}

int faces_find(struct faces *f, const struct nv12 *picture, struct face *found, int most, char *why, size_t why_size)
{
	enum { OUTPUTS = sizeof(output_names) / sizeof(output_names[0]) };
	if (picture->width != f->width || picture->height != f->height) {
		snprintf(why, why_size, "a %dx%d thumbnail came where the face finder was opened for %dx%d", picture->width,
			 picture->height, f->width, f->height);
		return -1;
	}
	fill_input(f, picture);
	OrtValue *outputs[OUTPUTS] = { NULL };
	int count = -1;
	struct face_maps maps;
	if (!said_no(f, f->api->Run(f->session, NULL, &input_name, (const OrtValue *const *)&f->input_value, 1, output_names,
				    OUTPUTS, outputs),
		     why, why_size) &&
	    read_maps(f, outputs, &maps, why, why_size))
		count = faces_decode(&maps, f->input_width, f->input_height, f->width, f->height, found, most);
	for (int i = 0; i < OUTPUTS; i++)
		if (outputs[i])
			f->api->ReleaseValue(outputs[i]);
	return count;
}

void faces_close(struct faces *f)
{
	if (!f)
		return;
	if (f->api) {
		if (f->input_value)
			f->api->ReleaseValue(f->input_value);
		if (f->memory)
			f->api->ReleaseMemoryInfo(f->memory);
		if (f->session)
			f->api->ReleaseSession(f->session);
		if (f->env)
			f->api->ReleaseEnv(f->env);
	}
	free(f->input);
	free(f);
}
