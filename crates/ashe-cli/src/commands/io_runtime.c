#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

typedef void (*AsheCancelFn)(void *, uint64_t);
typedef struct AsheIoQueue AsheIoQueue;

typedef struct AsheIoResumeContext {
    struct AsheIoResumeContext *previous;
    AsheIoQueue *queue;
    uint64_t slot_state;
} AsheIoResumeContext;

enum AsheIoState {
    ASHE_IO_NOT_STARTED,
    ASHE_IO_RUNNING,
    ASHE_IO_READY,
    ASHE_IO_WAITING,
    ASHE_IO_CANCEL_REQUESTED,
    ASHE_IO_COMPLETE,
};

typedef struct {
    uint32_t generation;
    enum AsheIoState state;
    AsheCancelFn cancel;
    void *cancel_context;
    bool parked;
    bool park_requested;
    // Prevent queue destruction while an external producer retains this generation.
    bool operation_owned;
    uint64_t poll_count;
    void *frame;
    AsheIoQueue *child_queue;
    uint32_t parked_waiter_slot;
} AsheIoSlot;

struct AsheIoQueue {
    pthread_mutex_t mutex;
    pthread_cond_t changed;
    pthread_t owner;
    size_t count;
    size_t ready_count;
    size_t *ready;
    AsheIoSlot *slots;
    uint64_t root_wait_calls;
    int32_t root_wait_slot;
    AsheIoQueue *previous_queue;
    uint32_t previous_slot;
    bool previous_slot_valid;
};

static _Thread_local AsheIoQueue *current_queue;
static _Thread_local uint32_t current_slot;
static _Thread_local bool active_slot_valid;
static _Thread_local uint32_t resume_depth;
static _Thread_local AsheIoResumeContext *current_resume_context;
#ifdef ASHE_IO_TESTING
static uint64_t ashe_io_test_live_queues;
#endif

static void fail(void) { abort(); }

static void require_owner(const AsheIoQueue *queue) {
    if (!pthread_equal(queue->owner, pthread_self())) fail();
}

static void enqueue_locked(AsheIoQueue *queue, uint32_t slot) {
    for (size_t index = 0; index < queue->ready_count; ++index) {
        if (queue->ready[index] == slot) return;
    }
    if (queue->ready_count == queue->count) fail();
    queue->ready[queue->ready_count++] = slot;
}

static bool wake_owner_locked(AsheIoQueue *queue) {
    AsheIoSlot *owner = &queue->slots[0];
    if (owner->state != ASHE_IO_WAITING) return false;
    owner->state = ASHE_IO_READY;
    enqueue_locked(queue, 0);
    if (pthread_cond_signal(&queue->changed) != 0) fail();
    return true;
}

static void remove_ready_locked(AsheIoQueue *queue, uint32_t slot) {
    for (size_t index = 0; index < queue->ready_count; ++index) {
        if (queue->ready[index] != slot) continue;
        for (size_t next = index + 1; next < queue->ready_count; ++next) {
            queue->ready[next - 1] = queue->ready[next];
        }
        queue->ready_count--;
        return;
    }
}

static void wake_parent_queues(AsheIoQueue *child) {
    while (child->previous_slot_valid && child->previous_queue != NULL &&
           child->previous_slot < child->previous_queue->count) {
        AsheIoQueue *parent = child->previous_queue;
        uint32_t slot = child->previous_slot;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        AsheIoSlot *entry = &parent->slots[slot];
        if (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_RUNNING) {
            entry->state = ASHE_IO_READY;
            enqueue_locked(parent, slot);
            if (pthread_cond_signal(&parent->changed) != 0) fail();
        }
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
        child = parent;
    }
}

static void park_parent_queues(AsheIoQueue *child) {
    while (child->previous_slot_valid && child->previous_queue != NULL &&
           child->previous_slot < child->previous_queue->count) {
        AsheIoQueue *parent = child->previous_queue;
        uint32_t slot = child->previous_slot;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        AsheIoSlot *entry = &parent->slots[slot];
        if (entry->state == ASHE_IO_RUNNING) entry->state = ASHE_IO_WAITING;
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
        child = parent;
    }
}

static bool all_complete_locked(const AsheIoQueue *queue) {
    // Slot zero is the taskgroup owner; joins wait only for children.
    for (size_t index = 1; index < queue->count; ++index) {
        if (queue->slots[index].state != ASHE_IO_COMPLETE &&
            queue->slots[index].state != ASHE_IO_NOT_STARTED) return false;
    }
    return true;
}

static bool all_operations_released_locked(const AsheIoQueue *queue) {
    for (size_t index = 0; index < queue->count; ++index) {
        if (queue->slots[index].operation_owned) return false;
    }
    return true;
}

void *ashe_io_queue_create(uint32_t count) {
    if (count == 0) fail();
    AsheIoQueue *queue = calloc(1, sizeof(*queue));
    if (queue == NULL) fail();
    queue->slots = calloc(count, sizeof(*queue->slots));
    queue->ready = calloc(count, sizeof(*queue->ready));
    if (queue->slots == NULL || queue->ready == NULL) fail();
    queue->count = count;
    queue->root_wait_slot = -1;
    queue->owner = pthread_self();
    queue->previous_queue = current_queue;
    queue->previous_slot = current_slot;
    queue->previous_slot_valid = active_slot_valid;
    if (pthread_mutex_init(&queue->mutex, NULL) != 0 ||
        pthread_cond_init(&queue->changed, NULL) != 0) fail();
#ifdef ASHE_IO_TESTING
    ashe_io_test_live_queues++;
#endif
    return queue;
}

void ashe_io_queue_destroy(void *opaque) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) return;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (!all_complete_locked(queue)) fail();
    while (!all_operations_released_locked(queue)) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (queue->previous_slot_valid && queue->previous_queue != NULL &&
        queue->previous_slot < queue->previous_queue->count) {
        AsheIoQueue *parent = queue->previous_queue;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        if (parent->slots[queue->previous_slot].child_queue == queue) {
            parent->slots[queue->previous_slot].child_queue = NULL;
        }
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
    }
    for (AsheIoResumeContext *context = current_resume_context; context != NULL;
         context = context->previous) {
        if (context->queue == queue) {
            context->queue = queue->previous_queue;
            context->slot_state = ((uint64_t)queue->previous_slot_valid << 32) |
                                  queue->previous_slot;
        }
    }
    if (pthread_cond_destroy(&queue->changed) != 0 ||
        pthread_mutex_destroy(&queue->mutex) != 0) fail();
    if (current_queue == queue) {
        current_queue = queue->previous_queue;
        current_slot = queue->previous_slot;
        active_slot_valid = queue->previous_slot_valid;
    }
    free(queue->ready);
    free(queue->slots);
    free(queue);
#ifdef ASHE_IO_TESTING
    ashe_io_test_live_queues--;
#endif
}

void ashe_io_queue_start(void *opaque, uint32_t slot, void *frame) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (slot >= queue->count || queue->slots[slot].state != ASHE_IO_NOT_STARTED) fail();
    queue->slots[slot].state = ASHE_IO_RUNNING;
    queue->slots[slot].frame = frame;
    queue->slots[slot].parked_waiter_slot = UINT32_MAX;
    current_queue = queue;
    current_slot = slot;
    active_slot_valid = true;
    if (slot == 0 && queue->previous_queue == NULL &&
        current_resume_context != NULL && current_resume_context->queue == NULL) {
        current_resume_context->queue = queue;
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (slot == 0 && queue->previous_slot_valid && queue->previous_queue != NULL &&
        queue->previous_slot < queue->previous_queue->count) {
        AsheIoQueue *parent = queue->previous_queue;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        parent->slots[queue->previous_slot].child_queue = queue;
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
    }
}

void ashe_io_queue_enter(void *opaque, uint32_t slot) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL || slot >= queue->count) fail();
    require_owner(queue);
    current_queue = queue;
    current_slot = slot;
    active_slot_valid = true;
}

int32_t ashe_io_queue_next(void *opaque) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    for (;;) {
        // The owner is already executing the join and is never dispatched as a child.
        remove_ready_locked(queue, 0);
        if (queue->ready_count != 0 || all_complete_locked(queue)) break;
        if (queue->previous_slot_valid) {
            queue->slots[0].state = ASHE_IO_WAITING;
            queue->slots[0].parked = true;
            park_parent_queues(queue);
            if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
            return -2;
        }
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
    }
    if (queue->ready_count == 0) {
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
        return -1;
    }
    uint32_t slot = (uint32_t)queue->ready[0];
    for (size_t index = 1; index < queue->ready_count; ++index) {
        queue->ready[index - 1] = queue->ready[index];
    }
    queue->ready_count--;
    if (queue->slots[slot].state != ASHE_IO_READY) fail();
    queue->slots[slot].state = ASHE_IO_RUNNING;
    current_queue = queue;
    current_slot = slot;
    active_slot_valid = true;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return (int32_t)slot;
}

void *ashe_io_current_queue(void) { return current_queue; }

uint64_t ashe_io_register_current(AsheCancelFn cancel, void *context) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL || cancel == NULL) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_slot];
    if ((entry->state != ASHE_IO_RUNNING && entry->state != ASHE_IO_READY) ||
        entry->generation == UINT32_MAX) fail();
    while (entry->operation_owned) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
    }
    if (entry->state == ASHE_IO_READY) remove_ready_locked(queue, current_slot);
    entry->generation++;
    entry->state = ASHE_IO_WAITING;
    entry->parked = false;
    entry->park_requested = false;
    entry->operation_owned = true;
    entry->cancel = cancel;
    entry->cancel_context = context;
    uint64_t token = ((uint64_t)entry->generation << 32) | current_slot;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return token;
}

void ashe_io_retire(void *opaque, uint64_t token) {
    // The producer must make this its final queue access after completion or cancel ack.
    AsheIoQueue *queue = opaque;
    uint32_t slot = (uint32_t)token;
    uint32_t generation = (uint32_t)(token >> 32);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (slot < queue->count) {
        AsheIoSlot *entry = &queue->slots[slot];
        if (entry->generation == generation && entry->operation_owned &&
            entry->state != ASHE_IO_WAITING && entry->state != ASHE_IO_CANCEL_REQUESTED) {
            entry->operation_owned = false;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
}

void ashe_io_wake_complete(void *opaque, uint64_t token) {
    AsheIoQueue *queue = opaque;
    uint32_t slot = (uint32_t)token;
    uint32_t generation = (uint32_t)(token >> 32);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    bool wake_parent = false;
    if (slot < queue->count) {
        AsheIoSlot *entry = &queue->slots[slot];
        if (entry->generation == generation && entry->state == ASHE_IO_WAITING) {
            entry->state = ASHE_IO_READY;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            (void)wake_owner_locked(queue);
            enqueue_locked(queue, slot);
            wake_parent = queue->previous_slot_valid;
            if (pthread_cond_signal(&queue->changed) != 0) fail();
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (wake_parent) wake_parent_queues(queue);
}

void ashe_io_wake_cancelled(void *opaque, uint64_t token) {
    AsheIoQueue *queue = opaque;
    uint32_t slot = (uint32_t)token;
    uint32_t generation = (uint32_t)(token >> 32);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    bool wake_parent = false;
    if (slot < queue->count) {
        AsheIoSlot *entry = &queue->slots[slot];
        if (entry->generation == generation && entry->state == ASHE_IO_CANCEL_REQUESTED) {
            entry->state = ASHE_IO_READY;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            (void)wake_owner_locked(queue);
            enqueue_locked(queue, slot);
            wake_parent = queue->previous_slot_valid;
            if (pthread_cond_signal(&queue->changed) != 0) fail();
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (wake_parent) wake_parent_queues(queue);
}

void ashe_io_queue_finish(void *opaque, uint32_t slot, int32_t complete) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (slot >= queue->count) fail();
    AsheIoSlot *entry = &queue->slots[slot];
    entry->poll_count++;
    bool wake_parent = false;
    if (complete != 0) {
        bool wakes_owner = entry->parked_waiter_slot == 0;
        remove_ready_locked(queue, slot);
        entry->state = ASHE_IO_COMPLETE;
        entry->cancel = NULL;
        entry->cancel_context = NULL;
        if (entry->parked_waiter_slot < queue->count && entry->parked_waiter_slot != slot) {
            AsheIoSlot *waiter = &queue->slots[entry->parked_waiter_slot];
            if (waiter->state == ASHE_IO_WAITING) {
                waiter->state = ASHE_IO_READY;
                enqueue_locked(queue, entry->parked_waiter_slot);
            }
            entry->parked_waiter_slot = UINT32_MAX;
        }
        wake_parent = slot == 0 || wakes_owner || (slot != 0 && wake_owner_locked(queue));
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (entry->state == ASHE_IO_WAITING) {
        entry->parked = true;
        if (slot == 0) park_parent_queues(queue);
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (entry->state == ASHE_IO_RUNNING) {
        entry->state = ASHE_IO_READY;
        enqueue_locked(queue, slot);
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (wake_parent) wake_parent_queues(queue);
}

void ashe_io_queue_finish_current(int32_t complete) {
    if (current_queue == NULL) return;
    ashe_io_queue_finish(current_queue, current_slot, complete);
}

void ashe_io_request_cancel_current(void) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL) return;
    require_owner(queue);
    AsheCancelFn cancel = NULL;
    void *context = NULL;
    uint64_t token = 0;
    bool wake_parent = false;
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_slot];
    if (entry->state == ASHE_IO_WAITING) {
        if (entry->cancel != NULL) {
            entry->state = ASHE_IO_CANCEL_REQUESTED;
            cancel = entry->cancel;
            context = entry->cancel_context;
            token = ((uint64_t)entry->generation << 32) | current_slot;
        } else {
            // A waiter without an external operation must run its structured cleanup.
            entry->state = ASHE_IO_READY;
            enqueue_locked(queue, current_slot);
            wake_parent = queue->previous_slot_valid;
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    // The callback acknowledges only after the producer can no longer access this queue.
    if (cancel != NULL) cancel(context, token);
    if (wake_parent) wake_parent_queues(queue);
}

int32_t ashe_io_queue_wait_current(void) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL) return 1;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_slot];
    while (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
    }
    if (entry->state == ASHE_IO_READY) {
        for (size_t index = 0; index < queue->ready_count; ++index) {
            if (queue->ready[index] == current_slot) {
                for (size_t next = index + 1; next < queue->ready_count; ++next) {
                    queue->ready[next - 1] = queue->ready[next];
                }
                queue->ready_count--;
                break;
            }
        }
        entry->state = ASHE_IO_RUNNING;
    }
    int32_t ready = entry->state == ASHE_IO_RUNNING || entry->state == ASHE_IO_COMPLETE;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return ready;
}

static int32_t frame_slot_locked(AsheIoQueue *queue, const void *frame) {
    for (size_t index = 0; index < queue->count; ++index) {
        if (queue->slots[index].frame == frame) return (int32_t)index;
    }
    return -1;
}

void ashe_io_select_frame_current(void *frame) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL) return;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    int32_t slot = frame_slot_locked(queue, frame);
    if (slot >= 0) {
        current_slot = (uint32_t)slot;
        active_slot_valid = true;
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
}

void ashe_io_resume_begin(void *frame, AsheIoResumeContext *context) {
    if (context == NULL) fail();
    context->previous = current_resume_context;
    context->queue = current_queue;
    context->slot_state = ((uint64_t)active_slot_valid << 32) | current_slot;
    current_resume_context = context;
    int32_t slot = -1;
    if (current_queue != NULL) {
        if (pthread_mutex_lock(&current_queue->mutex) != 0) fail();
        slot = frame_slot_locked(current_queue, frame);
        AsheIoQueue *queue = current_queue;
        while (slot >= 0 && queue->slots[slot].child_queue != NULL) {
            AsheIoQueue *child = queue->slots[slot].child_queue;
            if (pthread_mutex_lock(&child->mutex) != 0) fail();
            int32_t child_slot = frame_slot_locked(child, frame);
            if (pthread_mutex_unlock(&child->mutex) != 0) fail();
            if (child_slot < 0) break;
            if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
            queue = child;
            if (pthread_mutex_lock(&queue->mutex) != 0) fail();
            current_queue = queue;
            slot = child_slot;
        }
        if (slot >= 0) {
            AsheIoSlot *entry = &queue->slots[slot];
            if (entry->state == ASHE_IO_READY || entry->state == ASHE_IO_WAITING ||
                entry->state == ASHE_IO_CANCEL_REQUESTED) {
                remove_ready_locked(queue, (uint32_t)slot);
                entry->state = ASHE_IO_RUNNING;
            }
        }
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    }
    if (slot >= 0) {
        current_slot = (uint32_t)slot;
        active_slot_valid = true;
    }
    if (resume_depth == UINT32_MAX) fail();
    resume_depth++;
}

void ashe_io_resume_end(AsheIoResumeContext *context) {
    if (resume_depth == 0) fail();
    resume_depth--;
    if (context == NULL || current_resume_context != context) fail();
    current_resume_context = context->previous;
    if (current_queue == context->queue) {
        current_slot = (uint32_t)context->slot_state;
        active_slot_valid = (context->slot_state >> 32) != 0;
    }
}

bool ashe_io_prepare_park(void *waiter, void *awaited) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL) return false;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    int32_t waiter_slot = frame_slot_locked(queue, waiter);
    int32_t awaited_slot = frame_slot_locked(queue, awaited);
    if (waiter_slot < 0 && active_slot_valid && current_slot < queue->count)
        waiter_slot = (int32_t)current_slot;
    if (waiter_slot >= 0) {
        current_slot = (uint32_t)waiter_slot;
        active_slot_valid = true;
    }
    bool waiter_waiting = waiter_slot >= 0 &&
        (queue->slots[waiter_slot].state == ASHE_IO_WAITING ||
         queue->slots[waiter_slot].state == ASHE_IO_CANCEL_REQUESTED);
    bool awaited_waiting = waiter_slot >= 0 && awaited_slot >= 0 &&
        awaited_slot != waiter_slot &&
        (queue->slots[awaited_slot].state == ASHE_IO_WAITING ||
         queue->slots[awaited_slot].state == ASHE_IO_CANCEL_REQUESTED);
    bool waiting = false;
    if (awaited_waiting) {
        remove_ready_locked(queue, (uint32_t)waiter_slot);
        queue->slots[waiter_slot].state = ASHE_IO_WAITING;
        queue->slots[waiter_slot].park_requested = true;
        if (waiter_slot == 0) park_parent_queues(queue);
        queue->slots[awaited_slot].parked_waiter_slot = (uint32_t)waiter_slot;
        queue->root_wait_slot = awaited_slot;
        waiting = true;
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (waiter_waiting && (awaited_slot < 0 || awaited_slot == waiter_slot)) {
        queue->slots[waiter_slot].park_requested = true;
        queue->root_wait_slot = waiter_slot;
        waiting = true;
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (waiter_slot >= 0) {
        if (queue->slots[waiter_slot].state == ASHE_IO_WAITING ||
            queue->slots[waiter_slot].state == ASHE_IO_CANCEL_REQUESTED) {
            queue->slots[waiter_slot].state = ASHE_IO_RUNNING;
        }
        queue->root_wait_slot = awaited_slot;
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return waiting;
}

int32_t ashe_io_wait_root(void) {
    AsheIoQueue *queue = current_queue;
    if (queue == NULL) return 0;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    queue->root_wait_calls++;
    int32_t slot = queue->root_wait_slot;
    if (slot < 0 || (size_t)slot >= queue->count) {
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
        return 0;
    }
    AsheIoSlot *entry = &queue->slots[slot];
    while (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
    }
    queue->root_wait_slot = -1;
    if (entry->state == ASHE_IO_READY) {
        remove_ready_locked(queue, (uint32_t)slot);
        entry->state = ASHE_IO_RUNNING;
        current_slot = (uint32_t)slot;
        active_slot_valid = true;
    }
    int32_t ready = entry->state == ASHE_IO_RUNNING || entry->state == ASHE_IO_COMPLETE;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return ready;
}

void ashe_io_queue_finish_frame(void *opaque, void *frame, int32_t complete) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) return;
    require_owner(queue);
    bool wake_parent = false;
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    int32_t slot = frame_slot_locked(queue, frame);
    if (slot >= 0) {
        AsheIoSlot *entry = &queue->slots[slot];
        entry->poll_count++;
        if (complete != 0) {
            bool wakes_owner = entry->parked_waiter_slot == 0;
            remove_ready_locked(queue, (uint32_t)slot);
            entry->state = ASHE_IO_COMPLETE;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            if (entry->parked_waiter_slot < queue->count &&
                entry->parked_waiter_slot != (uint32_t)slot) {
                AsheIoSlot *waiter = &queue->slots[entry->parked_waiter_slot];
                if (waiter->state == ASHE_IO_WAITING) {
                    waiter->state = ASHE_IO_READY;
                    enqueue_locked(queue, entry->parked_waiter_slot);
                }
                entry->parked_waiter_slot = UINT32_MAX;
            }
            wake_parent = slot == 0 || wakes_owner || (slot != 0 && wake_owner_locked(queue));
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        } else if (entry->state == ASHE_IO_WAITING) {
            entry->parked = true;
            if (slot == 0) park_parent_queues(queue);
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        } else if (entry->state == ASHE_IO_RUNNING) {
            entry->state = ASHE_IO_READY;
            enqueue_locked(queue, (uint32_t)slot);
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (wake_parent) wake_parent_queues(queue);
}
