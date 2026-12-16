#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

typedef enum {
  POLL_PENDING,
  POLL_READY,
} PollResult;

typedef struct {
  int state;
  int input;
  int loop_index;
  int accumulator;
  bool tracked_value_live;
} Frame;

static Frame *task_create(int input) {
  Frame *frame = malloc(sizeof(*frame));
  if (frame == NULL) abort();
  *frame = (Frame){
      .state = 0,
      .input = input,
      .loop_index = 0,
      .accumulator = 0,
      .tracked_value_live = true,
  };
  return frame;
}

static void frame_drop(Frame *frame) {
  if (frame->tracked_value_live) {
    frame->tracked_value_live = false;
    puts("dropped");
  }
}

static PollResult task_resume(Frame *frame) {
  switch (frame->state) {
  case 0:
    while (frame->loop_index < 2) {
      frame->accumulator += frame->loop_index + 1;
      ++frame->loop_index;
    }
    frame->state = 1;
    return POLL_PENDING;
  case 1:
    while (frame->loop_index < 4) {
      frame->accumulator += frame->loop_index + 1;
      ++frame->loop_index;
    }
    if (frame->input != 42 || frame->accumulator != 10) abort();
    frame->state = 2;
    puts("resumed");
    return POLL_READY;
  default:
    abort();
  }
}

static void task_destroy(Frame *frame) {
  frame_drop(frame);
  free(frame);
}

int main(void) {
  Frame *cancelled = task_create(0);
  if (task_resume(cancelled) != POLL_PENDING) abort();
  task_destroy(cancelled);

  Frame *completed = task_create(42);
  if (task_resume(completed) != POLL_PENDING) abort();
  if (task_resume(completed) != POLL_READY) abort();
  task_destroy(completed);
}
