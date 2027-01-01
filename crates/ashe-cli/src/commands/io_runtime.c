#include <pthread.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>

_Static_assert(sizeof(uintptr_t) <= sizeof(uint64_t),
               "frame lookup keys must fit in the internal index key");

#ifdef ASHE_IO2_DIAGNOSTICS
enum {
    ASHE_DIAG_READY_ENQUEUE_SCAN, ASHE_DIAG_READY_REMOVE_SCAN,
    ASHE_DIAG_READY_DEQUEUE_MOVES, ASHE_DIAG_GROUP_COMPLETION_SCAN,
    ASHE_DIAG_OPERATION_RELEASE_SCAN, ASHE_DIAG_FRAME_SCAN,
    ASHE_DIAG_EVENT_GROUP_SCAN, ASHE_DIAG_EVENT_SLOT_SCAN,
    ASHE_DIAG_EVENT_COUNT, ASHE_DIAG_EVENT_NS,
    ASHE_DIAG_OWNER_EVENT_POLLS, ASHE_DIAG_OWNER_EVENT_POLL_NS,
    ASHE_DIAG_MUTEX_LOCKS, ASHE_DIAG_MUTEX_WAIT_NS,
    ASHE_DIAG_FRAME_RESUMES, ASHE_DIAG_FRAME_RESUME_NS,
    ASHE_DIAG_LOOKUP_INDEX_PROBES, ASHE_DIAG_RESUME_TIMING_DROPPED,
    ASHE_DIAG_FRAME_INDEX_LOOKUPS, ASHE_DIAG_FRAME_INDEX_PROBES,
    ASHE_DIAG_COUNT,
};
static _Atomic uint64_t ashe_io_diagnostics[ASHE_DIAG_COUNT];

static uint64_t ashe_io_diagnostic_now_ns(void) {
    struct timespec time;
    if (clock_gettime(CLOCK_MONOTONIC, &time) != 0) return 0;
    return (uint64_t)time.tv_sec * UINT64_C(1000000000) + (uint64_t)time.tv_nsec;
}

static void ashe_io_diagnostic_add(size_t index, uint64_t value) {
    atomic_fetch_add_explicit(&ashe_io_diagnostics[index], value, memory_order_relaxed);
}

static int ashe_io_diagnostic_mutex_lock(pthread_mutex_t *mutex) {
    uint64_t start = ashe_io_diagnostic_now_ns();
    int result = pthread_mutex_lock(mutex);
    ashe_io_diagnostic_add(ASHE_DIAG_MUTEX_LOCKS, 1);
    ashe_io_diagnostic_add(ASHE_DIAG_MUTEX_WAIT_NS, ashe_io_diagnostic_now_ns() - start);
    return result;
}

#define pthread_mutex_lock(mutex) ashe_io_diagnostic_mutex_lock(mutex)

uint64_t ashe_io_runtime_diagnostic_metric(uint32_t index) {
    return index < ASHE_DIAG_COUNT
        ? atomic_load_explicit(&ashe_io_diagnostics[index], memory_order_relaxed)
        : 0;
}
#endif

extern uint32_t ashe_io_bridge_abi_version(void);
extern uint64_t ashe_io_sink_create(void);
extern uint64_t ashe_io_sink_group_create(uint64_t);
extern int32_t ashe_io_sink_group_destroy(uint64_t, uint64_t);
extern uint64_t ashe_io_sink_operation_register(uint64_t, uint64_t, uint32_t, uint32_t);
extern uint64_t ashe_io_sink_operation_handle(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_cancel(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_retire(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_poll_or_register(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_rearm_after_pending(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_complete(uint64_t, uint64_t);
extern uint64_t ashe_io_sink_next_event(uint64_t);
extern uint64_t ashe_io_sink_try_next_event(uint64_t);
extern int32_t ashe_io_sink_take_event(uint64_t, uint64_t);
extern int32_t ashe_io_sink_interrupt(uint64_t);
extern int32_t ashe_io_sink_close(uint64_t);
extern uint64_t ashe_io_wake_handle_retain(uint64_t);
extern int32_t ashe_io_wake_handle_release(uint64_t);
extern int32_t ashe_io_wake_notify(uint64_t, uint32_t);

typedef void (*AsheCancelFn)(void *, uint64_t);
typedef int32_t (*AsheProviderPollFn)(void *, uint64_t);
typedef struct AsheIoQueue AsheIoQueue;

typedef struct {
    uint64_t key;
    AsheIoQueue *group;
    uint32_t slot;
    uint32_t generation;
    bool occupied;
    bool tombstone;
} AsheIoLookupEntry;

typedef struct {
    AsheIoLookupEntry *entries;
    size_t capacity;
    size_t count;
    size_t tombstones;
} AsheIoLookupIndex;


typedef struct {
    AsheIoQueue *group;
    uint32_t slot;
    bool valid;
} AsheIoTaskId;

enum AsheIoWaitKind {
    ASHE_IO_WAIT_NONE,
    ASHE_IO_WAIT_OPERATION,
    ASHE_IO_WAIT_TASK,
    ASHE_IO_WAIT_GROUP,
};

typedef struct AsheIoResumeContext {
    struct AsheIoResumeContext *previous;
    AsheIoQueue *saved_group;
    uint32_t saved_slot;
    bool saved_valid;
    AsheIoQueue *resumed_group;
    uint32_t resumed_slot;
    bool resumed_valid;
} AsheIoResumeContext;

#ifdef ASHE_IO2_DIAGNOSTICS
typedef struct AsheIoDiagnosticResume {
    AsheIoResumeContext *context;
    uint64_t started_ns;
    struct AsheIoDiagnosticResume *previous;
} AsheIoDiagnosticResume;
static _Thread_local AsheIoDiagnosticResume *ashe_io_diagnostic_resume_stack;
#endif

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
    uint32_t frame_generation;
    AsheIoTaskId previous_frame_binding;
    uint32_t previous_frame_generation;
    enum AsheIoState state;
    AsheCancelFn cancel;
    void *cancel_context;
    AsheProviderPollFn provider_poll;
    bool parked;
    bool park_requested;
    bool operation_owned;
    bool operation_pending;
    uint64_t poll_count;
    uint64_t bridge_operation;
    uint64_t bridge_owner_handle;
    uint64_t producer_handle;
    uint64_t cancel_token;
    bool safe_external;
    bool external_ready;
    void *frame;
    AsheIoQueue *child_queue;
    enum AsheIoWaitKind wait_kind;
    AsheIoTaskId waiting_on;
    // A registration is the pair of `waiter` (on the awaited slot) and
    // `registered_on` (on the waiting slot). Both change only under the runtime's
    // wake_lock and name each other, and neither survives its group.
    AsheIoTaskId waiter;
    AsheIoTaskId registered_on;
} AsheIoSlot;

/* Lock order: a runtime's wake_lock, then group mutexes. Of two group mutexes the
 * child's is taken before its parent's (park_parent_group). No path takes a
 * wake_lock while it holds a group mutex. */
struct AsheIoQueue {
    pthread_mutex_t mutex;
    pthread_cond_t changed;
    // Initialized only on a runtime root. Guards every registration of the runtime:
    // wake propagation, which may run on a producer thread and follows raw group
    // pointers, holds it; so do registering and a group being destroyed.
    pthread_mutex_t wake_lock;
    pthread_t owner;
    size_t count;
    size_t ready_count;
    size_t *ready;
    AsheIoSlot *slots;
    uint64_t root_wait_calls;
    AsheIoTaskId parent_task;
    AsheIoQueue *runtime_root;
    AsheIoQueue *runtime_next;
    AsheIoQueue *runtime_groups;
    // Owner-only lookup; group destruction removes active operation entries before freeing it.
    AsheIoLookupIndex operation_index;
    // Owner-only frame bindings are live only while their coroutine allocations are alive.
    AsheIoLookupIndex frame_index;
    uint32_t next_frame_generation;
    uint64_t bridge_owner;
    uint64_t bridge_group;
    size_t active_safe_operations;
};

static _Thread_local AsheIoTaskId current_task;
static _Thread_local AsheIoTaskId root_wait_task;
static _Thread_local AsheIoQueue *root_wait_group;
static _Thread_local bool root_wait_for_group;
static _Thread_local AsheIoResumeContext *current_resume_context;
static void wait_for_sink_progress(AsheIoQueue *queue);
static bool process_sink_event(AsheIoQueue *root, uint64_t event);
static void poll_safe_operation(AsheIoQueue *group, uint32_t slot,
                                uint32_t generation, uint64_t operation);
#ifdef ASHE_IO_TESTING
static _Atomic uint64_t ashe_io_test_live_queues;
typedef void (*AsheIoTestPrepareHook)(void *, void *, uint32_t);
typedef void (*AsheIoTestFinishHook)(void *, uint32_t);
typedef void (*AsheIoTestRootWaitHook)(void);
typedef void (*AsheIoTestSafePollHook)(uint64_t);
typedef void (*AsheIoTestPropagateHook)(void *);
static AsheIoTestPrepareHook test_prepare_await_hook;
static AsheIoTestFinishHook test_finish_operation_hook;
static AsheIoTestRootWaitHook test_root_wait_hook;
static AsheIoTestSafePollHook test_safe_poll_hook;

void ashe_io_test_set_wakeup_hooks(AsheIoTestPrepareHook prepare_await,
                                   AsheIoTestFinishHook finish_operation) {
    test_prepare_await_hook = prepare_await;
    test_finish_operation_hook = finish_operation;
}

void ashe_io_test_set_root_wait_hook(AsheIoTestRootWaitHook hook) {
    test_root_wait_hook = hook;
}

static AsheIoTestPropagateHook test_propagate_hook;
// Runs with the waiter's group taken from its registration and not yet touched.
void ashe_io_test_set_propagate_hook(AsheIoTestPropagateHook hook) {
    test_propagate_hook = hook;
}
void ashe_io_test_set_safe_poll_hook(AsheIoTestSafePollHook hook) {
    test_safe_poll_hook = hook;
}
#endif

static void fail(void) { abort(); }

static AsheIoTaskId task_id(AsheIoQueue *group, uint32_t slot) {
    return (AsheIoTaskId){.group = group, .slot = slot, .valid = true};
}

static bool same_task(AsheIoTaskId left, AsheIoTaskId right) {
    return left.valid && right.valid && left.group == right.group && left.slot == right.slot;
}

static void require_owner(const AsheIoQueue *queue) {
    if (!pthread_equal(queue->owner, pthread_self())) fail();
}

static size_t lookup_index_hash(uint64_t key) {
    key ^= key >> 30;
    key *= UINT64_C(0xbf58476d1ce4e5b9);
    key ^= key >> 27;
    key *= UINT64_C(0x94d049bb133111eb);
    key ^= key >> 31;
    return (size_t)key;
}

static void lookup_index_insert_raw(AsheIoLookupIndex *table, AsheIoLookupEntry entry) {
    size_t mask = table->capacity - 1;
    size_t index = lookup_index_hash(entry.key) & mask;
    for (size_t probes = 0; probes < table->capacity; ++probes) {
        AsheIoLookupEntry *slot = &table->entries[index];
        if (!slot->occupied) {
            if (slot->tombstone) table->tombstones--;
            *slot = entry;
            slot->occupied = true;
            slot->tombstone = false;
            table->count++;
            return;
        }
        index = (index + 1) & mask;
    }
    fail();
}

static void lookup_index_reserve(AsheIoLookupIndex *table) {
    size_t capacity = table->capacity;
    size_t needed = table->count + table->tombstones + 1;
    if (capacity != 0 && needed < capacity - capacity / 3) return;
    size_t next_capacity = capacity == 0 ? 16 : capacity;
    if (capacity != 0 && table->count + 1 >= capacity - capacity / 3) {
        if (capacity > SIZE_MAX / 2) fail();
        next_capacity *= 2;
    }
    AsheIoLookupEntry *next = calloc(next_capacity, sizeof(*next));
    if (next == NULL) fail();
    AsheIoLookupEntry *old = table->entries;
    size_t old_capacity = table->capacity;
    table->entries = next;
    table->capacity = next_capacity;
    table->count = 0;
    table->tombstones = 0;
    for (size_t index = 0; index < old_capacity; ++index)
        if (old[index].occupied) lookup_index_insert_raw(table, old[index]);
    free(old);
}

static AsheIoLookupEntry *lookup_index_find(AsheIoQueue *root, AsheIoLookupIndex *table,
                                            uint64_t key) {
    require_owner(root);
    if (table->capacity == 0) return NULL;
    size_t mask = table->capacity - 1;
    size_t index = lookup_index_hash(key) & mask;
    for (size_t probes = 0; probes < table->capacity; ++probes) {
#ifdef ASHE_IO2_DIAGNOSTICS
        if (table == &root->operation_index)
            ashe_io_diagnostic_add(ASHE_DIAG_LOOKUP_INDEX_PROBES, 1);
        else if (table == &root->frame_index)
            ashe_io_diagnostic_add(ASHE_DIAG_FRAME_INDEX_PROBES, 1);
#endif
        AsheIoLookupEntry *entry = &table->entries[index];
        if (!entry->occupied && !entry->tombstone) return NULL;
        if (entry->occupied && entry->key == key) return entry;
        index = (index + 1) & mask;
    }
    return NULL;
}

static void lookup_index_insert(AsheIoQueue *root, AsheIoLookupIndex *table, uint64_t key,
                                AsheIoQueue *group, uint32_t slot, uint32_t generation) {
    require_owner(root);
    if (key == 0 || lookup_index_find(root, table, key) != NULL) fail();
    lookup_index_reserve(table);
    AsheIoLookupEntry entry = {
        .key = key,
        .group = group,
        .slot = slot,
        .generation = generation,
        .occupied = true,
    };
    lookup_index_insert_raw(table, entry);
}

static bool lookup_index_remove_if_present(AsheIoQueue *root, AsheIoLookupIndex *table,
                                           uint64_t key) {
    require_owner(root);
    AsheIoLookupEntry *entry = lookup_index_find(root, table, key);
    if (entry == NULL) return false;
    entry->occupied = false;
    entry->tombstone = true;
    entry->group = NULL;
    table->count--;
    table->tombstones++;
    return true;
}

static void lookup_index_remove(AsheIoQueue *root, AsheIoLookupIndex *table, uint64_t key) {
    if (!lookup_index_remove_if_present(root, table, key)) fail();
}


static void enqueue_locked(AsheIoQueue *queue, uint32_t slot) {
    for (size_t index = 0; index < queue->ready_count; ++index) {
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_READY_ENQUEUE_SCAN, 1);
#endif
        if (queue->ready[index] == slot) return;
    }
    if (queue->ready_count == queue->count) fail();
    queue->ready[queue->ready_count++] = slot;
}

static void remove_ready_locked(AsheIoQueue *queue, uint32_t slot) {
    for (size_t index = 0; index < queue->ready_count; ++index) {
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_READY_REMOVE_SCAN, 1);
#endif
        if (queue->ready[index] != slot) continue;
        for (size_t next = index + 1; next < queue->ready_count; ++next)
            queue->ready[next - 1] = queue->ready[next];
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_READY_DEQUEUE_MOVES,
                               queue->ready_count - index - 1);
#endif
        queue->ready_count--;
        return;
    }
}

static bool all_complete_locked(const AsheIoQueue *queue) {
    for (size_t index = 1; index < queue->count; ++index) {
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_GROUP_COMPLETION_SCAN, 1);
#endif
        if (queue->slots[index].state != ASHE_IO_COMPLETE &&
            queue->slots[index].state != ASHE_IO_NOT_STARTED) return false;
    }
    return true;
}

static bool all_operations_released_locked(const AsheIoQueue *queue) {
    for (size_t index = 0; index < queue->count; ++index) {
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_OPERATION_RELEASE_SCAN, 1);
#endif
        if (queue->slots[index].operation_owned) return false;
    }
    return true;
}

static void park_parent_group(AsheIoQueue *child) {
    AsheIoTaskId parent = child->parent_task;
    if (!parent.valid || parent.slot >= parent.group->count) return;
    AsheIoQueue *outer = parent.group;
    if (pthread_mutex_lock(&outer->mutex) != 0) fail();
    AsheIoSlot *entry = &outer->slots[parent.slot];
    if (entry->state == ASHE_IO_RUNNING || entry->state == ASHE_IO_READY ||
        (entry->state == ASHE_IO_WAITING && entry->wait_kind == ASHE_IO_WAIT_NONE)) {
        remove_ready_locked(outer, parent.slot);
        entry->state = ASHE_IO_WAITING;
        entry->wait_kind = ASHE_IO_WAIT_GROUP;
        entry->waiting_on = task_id(child, 0);
    }
    if (pthread_mutex_unlock(&outer->mutex) != 0) fail();
}

static bool make_ready_locked(AsheIoQueue *queue, uint32_t slot) {
    AsheIoSlot *entry = &queue->slots[slot];
    if ((entry->state != ASHE_IO_WAITING && entry->state != ASHE_IO_CANCEL_REQUESTED) ||
        entry->operation_pending || entry->waiting_on.valid) return false;
    entry->state = ASHE_IO_READY;
    entry->wait_kind = ASHE_IO_WAIT_NONE;
    enqueue_locked(queue, slot);
    if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    return true;
}

/* The caller holds the runtime's wake_lock, here and in the next two. */
static void drop_registration(AsheIoTaskId waiter) {
    AsheIoSlot *entry = &waiter.group->slots[waiter.slot];
    if (!entry->registered_on.valid) return;
    entry->registered_on.group->slots[entry->registered_on.slot].waiter = (AsheIoTaskId){0};
    entry->registered_on = (AsheIoTaskId){0};
}

/* A task has one waiter and a waiter awaits one task. */
static void register_waiter(AsheIoTaskId awaited, AsheIoTaskId waiter) {
    AsheIoSlot *target = &awaited.group->slots[awaited.slot];
    drop_registration(waiter);
    if (target->waiter.valid) drop_registration(target->waiter);
    target->waiter = waiter;
    waiter.group->slots[waiter.slot].registered_on = awaited;
}

static void propagate_locked(AsheIoTaskId task);

static bool wake_task_waiter(AsheIoTaskId source, AsheIoTaskId waiter) {
    if (!waiter.valid || waiter.slot >= waiter.group->count) return false;
    AsheIoQueue *group = waiter.group;
    if (pthread_mutex_lock(&group->mutex) != 0) fail();
    AsheIoSlot *entry = &group->slots[waiter.slot];
    bool matches = entry->state == ASHE_IO_WAITING &&
                   entry->wait_kind == ASHE_IO_WAIT_TASK &&
                   same_task(entry->waiting_on, source);
    if (matches) {
        entry->waiting_on = (AsheIoTaskId){0};
        entry->wait_kind = entry->operation_pending ? ASHE_IO_WAIT_OPERATION : ASHE_IO_WAIT_NONE;
    }
    bool woke = matches && make_ready_locked(group, waiter.slot);
    if (pthread_mutex_unlock(&group->mutex) != 0) fail();
    if (woke) propagate_locked(waiter);
    return woke;
}

static bool wake_group_waiter(AsheIoQueue *child, AsheIoTaskId waiter) {
    if (!waiter.valid || waiter.slot >= waiter.group->count) return false;
    AsheIoQueue *group = waiter.group;
    if (pthread_mutex_lock(&group->mutex) != 0) fail();
    AsheIoSlot *entry = &group->slots[waiter.slot];
    bool matches = entry->state == ASHE_IO_WAITING &&
                   entry->wait_kind == ASHE_IO_WAIT_GROUP &&
                   entry->waiting_on.group == child;
    if (matches) {
        entry->waiting_on = (AsheIoTaskId){0};
        entry->wait_kind = ASHE_IO_WAIT_NONE;
    }
    bool woke = matches && make_ready_locked(group, waiter.slot);
    if (pthread_mutex_unlock(&group->mutex) != 0) fail();
    if (woke) propagate_locked(waiter);
    return woke;
}

/* The caller holds the runtime's wake_lock. Calls no user code and never blocks on
 * anything but group mutexes. */
static void propagate_locked(AsheIoTaskId task) {
    if (!task.valid || task.slot >= task.group->count) return;
    AsheIoQueue *group = task.group;
    AsheIoTaskId waiter = {0};
    AsheIoTaskId owner = {0};
    AsheIoTaskId parent = {0};
    if (pthread_mutex_lock(&group->mutex) != 0) fail();
    AsheIoSlot *entry = &group->slots[task.slot];
    if (entry->state == ASHE_IO_READY || entry->state == ASHE_IO_COMPLETE) {
        waiter = entry->waiter;
        if (waiter.valid) drop_registration(waiter);
    }
    if (task.slot != 0) {
        AsheIoSlot *owner_entry = &group->slots[0];
        if (owner_entry->state == ASHE_IO_WAITING &&
            owner_entry->wait_kind == ASHE_IO_WAIT_GROUP &&
            !owner_entry->operation_pending &&
            (group->ready_count != 0 || all_complete_locked(group))) {
            owner_entry->waiting_on = (AsheIoTaskId){0};
            owner_entry->wait_kind = ASHE_IO_WAIT_NONE;
            if (make_ready_locked(group, 0)) owner = task_id(group, 0);
        }
    } else {
        parent = group->parent_task;
    }
    if (pthread_mutex_unlock(&group->mutex) != 0) fail();
#ifdef ASHE_IO_TESTING
    if (waiter.valid && test_propagate_hook != NULL) test_propagate_hook(waiter.group);
#endif
    (void)wake_task_waiter(task, waiter);
    if (owner.valid) propagate_locked(owner);
    if (parent.valid) (void)wake_group_waiter(group, parent);
}

/* `task` names a group the caller keeps alive: its owner, or a producer that has
 * not yet retired its operation there. That group keeps its runtime root alive. */
static void propagate_task_progress(AsheIoTaskId task) {
    if (!task.valid) return;
    AsheIoQueue *root = task.group->runtime_root;
    if (pthread_mutex_lock(&root->wake_lock) != 0) fail();
    propagate_locked(task);
    if (pthread_mutex_unlock(&root->wake_lock) != 0) fail();
}

/* Once this returns no propagation is inside the group and none can reach it
 * again: no registration names it, and a child group, the only other way in, is
 * destroyed before its parent. Costs the group's own slots. */
static void withdraw_group(AsheIoQueue *queue) {
    AsheIoQueue *root = queue->runtime_root;
    if (pthread_mutex_lock(&root->wake_lock) != 0) fail();
    for (uint32_t slot = 0; slot < queue->count; ++slot) {
        drop_registration(task_id(queue, slot));
        if (queue->slots[slot].waiter.valid) drop_registration(queue->slots[slot].waiter);
    }
    if (pthread_mutex_unlock(&root->wake_lock) != 0) fail();
}

static int32_t frame_slot_locked(AsheIoQueue *queue, const void *frame) {
    if (frame == NULL) return -1;
#ifdef ASHE_IO2_DIAGNOSTICS
    ashe_io_diagnostic_add(ASHE_DIAG_FRAME_INDEX_LOOKUPS, 1);
#endif
    AsheIoQueue *root = queue->runtime_root;
    AsheIoLookupEntry *indexed = lookup_index_find(
        root, &root->frame_index, (uint64_t)(uintptr_t)frame);
    if (indexed == NULL || indexed->group != queue || indexed->slot >= queue->count)
        return -1;
    AsheIoSlot *entry = &queue->slots[indexed->slot];
    if (entry->frame != frame || entry->frame_generation != indexed->generation) fail();
    return (int32_t)indexed->slot;
}

static AsheIoTaskId find_frame_task(AsheIoQueue *group, const void *frame, bool deepest) {
    if (group == NULL || frame == NULL) return (AsheIoTaskId){0};
    AsheIoQueue *root = group->runtime_root;
#ifdef ASHE_IO2_DIAGNOSTICS
    ashe_io_diagnostic_add(ASHE_DIAG_FRAME_INDEX_LOOKUPS, 1);
#endif
    AsheIoLookupEntry *indexed = lookup_index_find(
        root, &root->frame_index, (uint64_t)(uintptr_t)frame);
    if (indexed == NULL) return (AsheIoTaskId){0};
    AsheIoTaskId task = task_id(indexed->group, indexed->slot);
    uint32_t generation = indexed->generation;
    AsheIoSlot *entry = &task.group->slots[task.slot];
    if (entry->frame != frame || entry->frame_generation != generation) fail();
    if (!deepest) {
        while (entry->previous_frame_binding.valid) {
            task = entry->previous_frame_binding;
            generation = entry->previous_frame_generation;
            if (task.slot >= task.group->count) fail();
            entry = &task.group->slots[task.slot];
            if (entry->frame != frame || entry->frame_generation != generation) fail();
        }
    }
    return task;
}

static void bind_frame(AsheIoQueue *queue, uint32_t slot, void *frame) {
    if (frame == NULL || slot >= queue->count) fail();
    AsheIoSlot *entry = &queue->slots[slot];
    AsheIoQueue *root = queue->runtime_root;
    if (root->next_frame_generation == UINT32_MAX) fail();
    entry->frame_generation = ++root->next_frame_generation;
    uint64_t key = (uint64_t)(uintptr_t)frame;
    AsheIoLookupEntry *previous = lookup_index_find(root, &root->frame_index, key);
    if (previous == NULL) {
        lookup_index_insert(root, &root->frame_index, key, queue, slot,
                            entry->frame_generation);
    } else {
        if (previous->group == queue && previous->slot == slot) fail();
        entry->previous_frame_binding = task_id(previous->group, previous->slot);
        entry->previous_frame_generation = previous->generation;
        previous->group = queue;
        previous->slot = slot;
        previous->generation = entry->frame_generation;
    }
    entry->frame = frame;
}

static void unbind_frame(AsheIoQueue *queue, uint32_t slot) {
    AsheIoSlot *entry = &queue->slots[slot];
    void *frame = entry->frame;
    if (frame == NULL) return;
    AsheIoQueue *root = queue->runtime_root;
    uint64_t key = (uint64_t)(uintptr_t)frame;
    AsheIoLookupEntry *indexed = lookup_index_find(root, &root->frame_index, key);
    if (indexed == NULL || indexed->group != queue || indexed->slot != slot ||
        indexed->generation != entry->frame_generation) fail();
    if (entry->previous_frame_binding.valid) {
        AsheIoTaskId previous = entry->previous_frame_binding;
        if (previous.slot >= previous.group->count) fail();
        AsheIoSlot *previous_entry = &previous.group->slots[previous.slot];
        if (previous_entry->frame != frame ||
            previous_entry->frame_generation != entry->previous_frame_generation) fail();
        indexed->group = previous.group;
        indexed->slot = previous.slot;
        indexed->generation = entry->previous_frame_generation;
    } else {
        lookup_index_remove(root, &root->frame_index, key);
    }
    entry->frame = NULL;
    entry->previous_frame_binding = (AsheIoTaskId){0};
    entry->previous_frame_generation = 0;
}

static AsheIoQueue *current_runtime_root(void) {
    if (current_task.valid) return current_task.group->runtime_root;
    for (AsheIoResumeContext *context = current_resume_context; context != NULL;
         context = context->previous) {
        if (context->resumed_valid && context->resumed_group != NULL)
            return context->resumed_group->runtime_root;
        if (context->saved_valid && context->saved_group != NULL)
            return context->saved_group->runtime_root;
    }
    return NULL;
}

void ashe_io_frame_destroying(void *frame) {
    if (frame == NULL) return;
    AsheIoQueue *root = current_runtime_root();
    if (root == NULL || root->bridge_owner == 0) return;
    uint64_t key = (uint64_t)(uintptr_t)frame;
#ifdef ASHE_IO2_DIAGNOSTICS
    ashe_io_diagnostic_add(ASHE_DIAG_FRAME_INDEX_LOOKUPS, 1);
#endif
    AsheIoLookupEntry *indexed = lookup_index_find(root, &root->frame_index, key);
    if (indexed == NULL) return;
    AsheIoTaskId task = task_id(indexed->group, indexed->slot);
    uint32_t generation = indexed->generation;
    while (task.valid) {
        if (task.slot >= task.group->count) fail();
        AsheIoSlot *entry = &task.group->slots[task.slot];
        if (entry->frame != frame || entry->frame_generation != generation) fail();
        AsheIoTaskId previous = entry->previous_frame_binding;
        uint32_t previous_generation = entry->previous_frame_generation;
        entry->frame = NULL;
        entry->previous_frame_binding = (AsheIoTaskId){0};
        entry->previous_frame_generation = 0;
        task = previous;
        generation = previous_generation;
    }
    lookup_index_remove(root, &root->frame_index, key);
}

static AsheIoQueue *outermost_group(AsheIoQueue *group) {
    while (group != NULL) {
        if (!group->parent_task.valid) return group;
        group = group->parent_task.group;
    }
    return group;
}

static AsheIoTaskId find_frame_from_current(const void *frame) {
    return current_task.valid
        ? find_frame_task(outermost_group(current_task.group), frame, true)
        : (AsheIoTaskId){0};
}

static AsheIoTaskId find_future_task_from_current(const void *frame) {
    return current_task.valid
        ? find_frame_task(outermost_group(current_task.group), frame, false)
        : (AsheIoTaskId){0};
}

void *ashe_io_queue_create(uint32_t count) {
    if (count == 0 || ashe_io_bridge_abi_version() != 2) fail();
    AsheIoQueue *queue = calloc(1, sizeof(*queue));
    if (queue == NULL) fail();
    queue->slots = calloc(count, sizeof(*queue->slots));
    queue->ready = calloc(count, sizeof(*queue->ready));
    if (queue->slots == NULL || queue->ready == NULL) fail();
    queue->count = count;
    queue->owner = pthread_self();
    queue->parent_task = current_task;
    if (pthread_mutex_init(&queue->mutex, NULL) != 0 ||
        pthread_cond_init(&queue->changed, NULL) != 0) fail();
    if (!queue->parent_task.valid) {
        if (pthread_mutex_init(&queue->wake_lock, NULL) != 0) fail();
        queue->runtime_root = queue;
        queue->bridge_owner = ashe_io_sink_create();
        if (queue->bridge_owner == 0) fail();
        queue->runtime_groups = queue;
    } else {
        AsheIoQueue *root = outermost_group(queue->parent_task.group);
        if (root == NULL || root->bridge_owner == 0) fail();
        queue->runtime_root = root;
        queue->bridge_owner = root->bridge_owner;
        queue->runtime_next = root->runtime_groups;
        root->runtime_groups = queue;
    }
    queue->bridge_group = ashe_io_sink_group_create(queue->bridge_owner);
    if (queue->bridge_group == 0) fail();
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
    while (!all_operations_released_locked(queue))
        wait_for_sink_progress(queue);
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    withdraw_group(queue);
    AsheIoQueue *root = queue->runtime_root;
    for (uint32_t slot = 0; slot < queue->count; ++slot) unbind_frame(queue, slot);
    if (ashe_io_sink_group_destroy(queue->bridge_owner, queue->bridge_group) != 0) fail();
    if (queue == root) {
        if (root->runtime_groups != root || root->active_safe_operations != 0 ||
            root->operation_index.count != 0 || root->frame_index.count != 0) fail();
        root->runtime_groups = NULL;
        if (ashe_io_sink_close(root->bridge_owner) != 0) fail();
        root->bridge_owner = 0;
        free(root->operation_index.entries);
        root->operation_index = (AsheIoLookupIndex){0};
        free(root->frame_index.entries);
        root->frame_index = (AsheIoLookupIndex){0};
    } else {
        AsheIoQueue **link = &root->runtime_groups;
        while (*link != NULL && *link != queue) link = &(*link)->runtime_next;
        if (*link != queue) fail();
        *link = queue->runtime_next;
    }
    if (queue->parent_task.valid && queue->parent_task.slot < queue->parent_task.group->count) {
        AsheIoQueue *parent = queue->parent_task.group;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        if (parent->slots[queue->parent_task.slot].child_queue == queue)
            parent->slots[queue->parent_task.slot].child_queue = NULL;
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
    }
    for (AsheIoResumeContext *context = current_resume_context; context != NULL;
         context = context->previous) {
        if (context->saved_group == queue) {
            context->saved_group = queue->parent_task.group;
            context->saved_slot = queue->parent_task.slot;
            context->saved_valid = queue->parent_task.valid;
        }
        if (context->resumed_group == queue) {
            context->resumed_group = queue->parent_task.group;
            context->resumed_slot = queue->parent_task.slot;
            context->resumed_valid = queue->parent_task.valid;
        }
    }
    if (root_wait_group == queue) {
        root_wait_group = NULL;
        root_wait_task = queue->parent_task;
        root_wait_for_group = false;
    }
    if (pthread_cond_destroy(&queue->changed) != 0 ||
        pthread_mutex_destroy(&queue->mutex) != 0) fail();
    if (current_task.group == queue) current_task = queue->parent_task;
    if (queue == root && pthread_mutex_destroy(&queue->wake_lock) != 0) fail();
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
    if (slot == 0) {
        current_task = task_id(queue, 0);
        if (!queue->parent_task.valid && current_resume_context != NULL &&
            !current_resume_context->saved_valid) {
            current_resume_context->saved_group = queue;
            current_resume_context->saved_slot = 0;
            current_resume_context->saved_valid = true;
            current_resume_context->resumed_group = queue;
            current_resume_context->resumed_slot = 0;
            current_resume_context->resumed_valid = true;
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    bind_frame(queue, slot, frame);
    if (slot == 0 && queue->parent_task.valid &&
        queue->parent_task.slot < queue->parent_task.group->count) {
        AsheIoQueue *parent = queue->parent_task.group;
        if (pthread_mutex_lock(&parent->mutex) != 0) fail();
        parent->slots[queue->parent_task.slot].child_queue = queue;
        if (pthread_mutex_unlock(&parent->mutex) != 0) fail();
    }
}

void ashe_io_queue_enter(void *opaque, uint32_t slot) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL || slot >= queue->count) fail();
    require_owner(queue);
    current_task = task_id(queue, slot);
}

int32_t ashe_io_queue_next(void *opaque) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) fail();
    require_owner(queue);
    if (queue->runtime_root->bridge_owner != 0) {
        uint64_t event = ashe_io_sink_try_next_event(queue->runtime_root->bridge_owner);
        if (event != 0) (void)process_sink_event(queue->runtime_root, event);
    }
    // The dispatcher resumes in the group owner even after polling a child slot.
    current_task = task_id(queue, 0);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    for (;;) {
        remove_ready_locked(queue, 0);
        if (queue->slots[0].state == ASHE_IO_READY) {
            queue->slots[0].state = ASHE_IO_RUNNING;
            queue->slots[0].wait_kind = ASHE_IO_WAIT_NONE;
            queue->slots[0].waiting_on = (AsheIoTaskId){0};
        }
        if (queue->ready_count != 0 || all_complete_locked(queue)) break;
        if (queue->parent_task.valid) {
            AsheIoSlot *owner = &queue->slots[0];
            owner->state = ASHE_IO_WAITING;
            owner->wait_kind = ASHE_IO_WAIT_GROUP;
            owner->waiting_on = task_id(queue, 0);
            owner->parked = true;
            park_parent_group(queue);
            root_wait_group = queue;
            root_wait_for_group = true;
            root_wait_task = (AsheIoTaskId){0};
            if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
            return -2;
        }
        // A standalone synchronous main waits for external notifications while children are pending.
        wait_for_sink_progress(queue);
    }
    if (queue->ready_count == 0) {
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
        return -1;
    }
    uint32_t slot = (uint32_t)queue->ready[0];
#ifdef ASHE_IO2_DIAGNOSTICS
    ashe_io_diagnostic_add(ASHE_DIAG_READY_DEQUEUE_MOVES, queue->ready_count - 1);
#endif
    for (size_t index = 1; index < queue->ready_count; ++index)
        queue->ready[index - 1] = queue->ready[index];
    queue->ready_count--;
    if (queue->slots[slot].state != ASHE_IO_READY) fail();
    queue->slots[slot].state = ASHE_IO_RUNNING;
    queue->slots[slot].wait_kind = ASHE_IO_WAIT_NONE;
    queue->slots[slot].waiting_on = (AsheIoTaskId){0};
    current_task = task_id(queue, slot);
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return (int32_t)slot;
}

void *ashe_io_current_queue(void) { return current_task.valid ? current_task.group : NULL; }

uint64_t ashe_io_register_current(AsheCancelFn cancel, void *context) {
    AsheIoQueue *queue = ashe_io_current_queue();
    if (queue == NULL || cancel == NULL || current_task.slot >= queue->count) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_task.slot];
    if ((entry->state != ASHE_IO_RUNNING && entry->state != ASHE_IO_READY) ||
        entry->generation == UINT32_MAX) fail();
    while (entry->operation_owned)
        wait_for_sink_progress(queue);
    if (entry->state == ASHE_IO_READY) remove_ready_locked(queue, current_task.slot);
    entry->generation++;
    entry->state = ASHE_IO_WAITING;
    entry->wait_kind = ASHE_IO_WAIT_OPERATION;
    entry->operation_pending = true;
    entry->parked = false;
    entry->park_requested = false;
    entry->operation_owned = true;
    entry->cancel = cancel;
    entry->cancel_context = context;
    uint64_t token = ((uint64_t)entry->generation << 32) | current_task.slot;
    entry->cancel_token = token;
    entry->safe_external = false;
    entry->bridge_operation = 0;
    entry->bridge_owner_handle = 0;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return token;
}

uint64_t ashe_io_safe_register_current(AsheCancelFn cancel, AsheProviderPollFn poll,
                                       void *context) {
    AsheIoQueue *queue = ashe_io_current_queue();
    if (queue == NULL || cancel == NULL || poll == NULL ||
        current_task.slot >= queue->count) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_task.slot];
    if ((entry->state != ASHE_IO_RUNNING && entry->state != ASHE_IO_READY) ||
        entry->generation == UINT32_MAX) fail();
    while (entry->operation_owned)
        wait_for_sink_progress(queue);
    if (entry->state == ASHE_IO_READY) remove_ready_locked(queue, current_task.slot);
    entry->generation++;
    entry->state = ASHE_IO_WAITING;
    entry->wait_kind = ASHE_IO_WAIT_OPERATION;
    entry->operation_pending = true;
    entry->parked = false;
    entry->park_requested = false;
    entry->operation_owned = true;
    entry->cancel = cancel;
    entry->cancel_context = context;
    entry->provider_poll = poll;
    entry->safe_external = true;
    entry->external_ready = false;
    uint32_t slot = current_task.slot;
    uint32_t generation = entry->generation;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();

    AsheIoQueue *root = queue->runtime_root;
    uint64_t operation = ashe_io_sink_operation_register(
        root->bridge_owner, queue->bridge_group, slot, generation);
    if (operation == 0) fail();
    uint64_t owner_handle = ashe_io_sink_operation_handle(root->bridge_owner, operation);
    if (owner_handle == 0) fail();
    uint64_t producer_handle = ashe_io_wake_handle_retain(owner_handle);
    if (producer_handle == 0) fail();

    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    entry = &queue->slots[slot];
    if (!entry->operation_owned || entry->generation != generation || !entry->safe_external)
        fail();
    entry->bridge_operation = operation;
    entry->bridge_owner_handle = owner_handle;
    entry->producer_handle = producer_handle;
    entry->cancel_token = producer_handle;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    lookup_index_insert(root, &root->operation_index, operation, queue, slot, generation);
    root->active_safe_operations++;
    poll_safe_operation(queue, slot, generation, operation);
    return producer_handle;
}

uint64_t ashe_io_safe_retain(uint64_t handle) {
    return ashe_io_wake_handle_retain(handle);
}

int32_t ashe_io_safe_release(uint64_t handle) {
    return ashe_io_wake_handle_release(handle);
}

int32_t ashe_io_safe_notify(uint64_t handle, uint32_t event) {
    return ashe_io_wake_notify(handle, event);
}

static void retire_operation(AsheIoQueue *queue, uint64_t token, bool interrupt_sink) {
    uint32_t slot = (uint32_t)token;
    uint32_t generation = (uint32_t)(token >> 32);
    if (queue == NULL || pthread_mutex_lock(&queue->mutex) != 0) fail();
    bool retired = false;
    if (slot < queue->count) {
        AsheIoSlot *entry = &queue->slots[slot];
        if (entry->generation == generation && entry->operation_owned &&
            !entry->operation_pending) {
            entry->operation_owned = false;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            entry->provider_poll = NULL;
            retired = true;
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        }
    }
    if (retired && interrupt_sink && queue->runtime_root->bridge_owner != 0) {
        // Keep the owner handle alive until the sink waiter has been signaled.
        if (ashe_io_sink_interrupt(queue->runtime_root->bridge_owner) < 0) fail();
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
}

void ashe_io_retire(void *opaque, uint64_t token) {
    retire_operation(opaque, token, true);
}

static bool finish_operation_internal(AsheIoQueue *queue, uint64_t token, bool cancelled,
                                      bool interrupt_sink) {
    uint32_t slot = (uint32_t)token;
    uint32_t generation = (uint32_t)(token >> 32);
    bool progressed = false;
#ifdef ASHE_IO_TESTING
    if (test_finish_operation_hook != NULL) test_finish_operation_hook(queue, slot);
#endif
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (slot < queue->count) {
        AsheIoSlot *entry = &queue->slots[slot];
        bool cancellation_requested = entry->state == ASHE_IO_CANCEL_REQUESTED;
        bool expected = cancellation_requested ||
                        (!cancelled && entry->state == ASHE_IO_WAITING);
        bool already_complete = entry->state == ASHE_IO_COMPLETE;
        if (entry->generation == generation && entry->operation_owned &&
            entry->operation_pending && (expected || already_complete)) {
            entry->operation_pending = false;
            entry->cancel = NULL;
            entry->cancel_context = NULL;
            entry->provider_poll = NULL;
            if (!already_complete && !entry->waiting_on.valid) {
                entry->state = ASHE_IO_READY;
                entry->wait_kind = ASHE_IO_WAIT_NONE;
                enqueue_locked(queue, slot);
                progressed = true;
            }
            if (pthread_cond_broadcast(&queue->changed) != 0) fail();
        }
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (interrupt_sink && queue->runtime_root->bridge_owner != 0 &&
        ashe_io_sink_interrupt(queue->runtime_root->bridge_owner) < 0) fail();
    if (progressed) propagate_task_progress(task_id(queue, slot));
    return progressed;
}

static bool finish_operation(AsheIoQueue *queue, uint64_t token, bool cancelled) {
    return finish_operation_internal(queue, token, cancelled, true);
}

static void poll_safe_operation(AsheIoQueue *group, uint32_t slot,
                                uint32_t generation, uint64_t operation) {
    AsheIoQueue *root = group->runtime_root;
    for (;;) {
        if (pthread_mutex_lock(&group->mutex) != 0) fail();
        AsheIoSlot *entry = &group->slots[slot];
        if (entry->generation != generation || !entry->safe_external ||
            entry->bridge_operation != operation || !entry->operation_pending ||
            entry->provider_poll == NULL) fail();
        AsheProviderPollFn poll = entry->provider_poll;
        void *context = entry->cancel_context;
        uint64_t producer_handle = entry->producer_handle;
        if (pthread_mutex_unlock(&group->mutex) != 0) fail();

#ifdef ASHE_IO_TESTING
        if (test_safe_poll_hook != NULL) test_safe_poll_hook(producer_handle);
#endif
        int32_t armed = ashe_io_sink_operation_poll_or_register(root->bridge_owner, operation);
        if (armed == 9 || armed == 10) return;
        if (armed != 7 && armed != 8) fail();

        int32_t provider_result = poll(context, producer_handle);
        if (provider_result == 1) {
            int32_t completed = ashe_io_sink_operation_complete(root->bridge_owner, operation);
            if (completed != 0 && completed != 1 && completed != 4) fail();
            return;
        }
        if (provider_result != 0) fail();

        armed = ashe_io_sink_operation_rearm_after_pending(root->bridge_owner, operation);
        if (armed == 7 || armed == 8 || armed == 9 || armed == 10) return;
        fail();
    }
}

static bool process_sink_event(AsheIoQueue *root, uint64_t event) {
    if (event == UINT64_MAX - 1) return false;
#ifdef ASHE_IO2_DIAGNOSTICS
    uint64_t event_started = ashe_io_diagnostic_now_ns();
    ashe_io_diagnostic_add(ASHE_DIAG_EVENT_COUNT, 1);
#endif
    if (event == UINT64_MAX || event == 0) fail();
    int32_t flags = ashe_io_sink_take_event(root->bridge_owner, event);
    if (flags < 0) fail();
    AsheIoLookupEntry *indexed = lookup_index_find(root, &root->operation_index, event);
    if (indexed == NULL) fail();
    AsheIoQueue *owner_group = indexed->group;
    uint32_t owner_slot = indexed->slot;
    uint32_t owner_generation = indexed->generation;
    uint64_t owner_handle = 0;
    if (owner_group == NULL || owner_slot >= owner_group->count ||
        pthread_mutex_lock(&owner_group->mutex) != 0) fail();
    AsheIoSlot *owner_entry = &owner_group->slots[owner_slot];
    if (!owner_entry->safe_external || owner_entry->bridge_operation != event ||
        owner_entry->generation != owner_generation) fail();
    owner_handle = owner_entry->bridge_owner_handle;
    if ((flags & 1) != 0) owner_entry->external_ready = true;
    if (pthread_mutex_unlock(&owner_group->mutex) != 0) fail();
    if ((flags & 6) == 6) fail();
    if ((flags & 1) != 0 && (flags & 6) == 0) {
#ifdef ASHE_IO2_DIAGNOSTICS
        uint64_t resume_started = ashe_io_diagnostic_now_ns();
#endif
        poll_safe_operation(owner_group, owner_slot, owner_generation, event);
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_OWNER_EVENT_POLLS, 1);
        ashe_io_diagnostic_add(ASHE_DIAG_OWNER_EVENT_POLL_NS,
                               ashe_io_diagnostic_now_ns() - resume_started);
        ashe_io_diagnostic_add(ASHE_DIAG_EVENT_NS,
                               ashe_io_diagnostic_now_ns() - event_started);
#endif
        return true;
    }
    if ((flags & 6) == 0) {
#ifdef ASHE_IO2_DIAGNOSTICS
        ashe_io_diagnostic_add(ASHE_DIAG_EVENT_NS,
                               ashe_io_diagnostic_now_ns() - event_started);
#endif
        return false;
    }
    uint64_t token = ((uint64_t)owner_generation << 32) | owner_slot;
    bool cancelled = (flags & 4) != 0;
    (void)finish_operation_internal(owner_group, token, cancelled, false);
    if (ashe_io_sink_operation_retire(root->bridge_owner, event) != 0) fail();
    if (ashe_io_wake_handle_release(owner_handle) != 0) fail();
    lookup_index_remove(root, &root->operation_index, event);
    if (pthread_mutex_lock(&owner_group->mutex) != 0) fail();
    AsheIoSlot *entry = &owner_group->slots[owner_slot];
    if (entry->generation != owner_generation || entry->bridge_operation != event ||
        !entry->operation_owned || entry->operation_pending) fail();
    entry->bridge_operation = 0;
    entry->bridge_owner_handle = 0;
    entry->safe_external = false;
    if (pthread_mutex_unlock(&owner_group->mutex) != 0) fail();
    retire_operation(owner_group, token, false);
    if (root->active_safe_operations == 0) fail();
    root->active_safe_operations--;
#ifdef ASHE_IO2_DIAGNOSTICS
    ashe_io_diagnostic_add(ASHE_DIAG_EVENT_NS,
                           ashe_io_diagnostic_now_ns() - event_started);
#endif
    return true;
}

static void wait_for_sink_progress(AsheIoQueue *queue) {
    AsheIoQueue *root = queue->runtime_root;
    if (root->active_safe_operations == 0) {
        if (pthread_cond_wait(&queue->changed, &queue->mutex) != 0) fail();
        return;
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
#ifdef ASHE_IO_TESTING
    if (test_root_wait_hook != NULL) test_root_wait_hook();
#endif
    uint64_t event = ashe_io_sink_next_event(root->bridge_owner);
    (void)process_sink_event(root, event);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
}

void ashe_io_wake_complete(void *opaque, uint64_t token) {
    AsheIoQueue *queue = opaque;
    if (queue != NULL) (void)finish_operation(queue, token, false);
}

void ashe_io_wake_cancelled(void *opaque, uint64_t token) {
    AsheIoQueue *queue = opaque;
    if (queue != NULL) (void)finish_operation(queue, token, true);
}

void ashe_io_queue_finish(void *opaque, uint32_t slot, int32_t complete) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) fail();
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    if (slot >= queue->count) fail();
    AsheIoSlot *entry = &queue->slots[slot];
    entry->poll_count++;
    bool progressed = false;
    if (complete != 0) {
        remove_ready_locked(queue, slot);
        entry->state = ASHE_IO_COMPLETE;
        entry->wait_kind = ASHE_IO_WAIT_NONE;
        entry->waiting_on = (AsheIoTaskId){0};
        entry->cancel = NULL;
        entry->cancel_context = NULL;
        progressed = true;
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED) {
        entry->parked = true;
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    } else if (entry->state == ASHE_IO_RUNNING) {
        entry->state = ASHE_IO_READY;
        enqueue_locked(queue, slot);
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (progressed) propagate_task_progress(task_id(queue, slot));
}

void ashe_io_queue_finish_current(int32_t complete) {
    if (current_task.valid) ashe_io_queue_finish(current_task.group, current_task.slot, complete);
}

void ashe_io_request_cancel_current(void) {
    if (!current_task.valid) return;
    AsheIoQueue *queue = current_task.group;
    require_owner(queue);
    AsheCancelFn cancel = NULL;
    void *context = NULL;
    uint64_t token = 0;
    bool progressed = false;
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_task.slot];
    if (entry->operation_pending && entry->cancel != NULL &&
        entry->state != ASHE_IO_CANCEL_REQUESTED) {
        bool cancellation_won = true;
        if (entry->safe_external) {
            int32_t status = ashe_io_sink_operation_cancel(
                queue->runtime_root->bridge_owner, entry->bridge_operation);
            if (status == 5) cancellation_won = false;
            else if (status != 4) fail();
        }
        if (cancellation_won) {
            entry->state = ASHE_IO_CANCEL_REQUESTED;
            cancel = entry->cancel;
            context = entry->cancel_context;
            token = entry->safe_external
                ? entry->cancel_token
                : ((uint64_t)entry->generation << 32) | current_task.slot;
        }
    } else if (!entry->operation_pending &&
               (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED)) {
        entry->waiting_on = (AsheIoTaskId){0};
        entry->wait_kind = ASHE_IO_WAIT_NONE;
        entry->operation_pending = false;
        entry->state = ASHE_IO_READY;
        enqueue_locked(queue, current_task.slot);
        progressed = true;
        if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    }
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (cancel != NULL) cancel(context, token);
    if (progressed) propagate_task_progress(current_task);
}

int32_t ashe_io_queue_wait_current(void) {
    if (!current_task.valid) return 1;
    AsheIoQueue *queue = current_task.group;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    AsheIoSlot *entry = &queue->slots[current_task.slot];
    while (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED)
        wait_for_sink_progress(queue);
    if (entry->state == ASHE_IO_READY) {
        remove_ready_locked(queue, current_task.slot);
        entry->state = ASHE_IO_RUNNING;
    }
    int32_t ready = entry->state == ASHE_IO_RUNNING || entry->state == ASHE_IO_COMPLETE;
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    return ready;
}

void ashe_io_frame_destroying(void *frame);

void ashe_io_select_frame_current(void *frame) {
    AsheIoTaskId found = find_frame_from_current(frame);
    if (found.valid) current_task = found;
}

void ashe_io_resume_begin(void *frame, AsheIoResumeContext *context) {
    if (context == NULL) fail();
#ifdef ASHE_IO2_DIAGNOSTICS
    AsheIoDiagnosticResume *timing = malloc(sizeof(*timing));
    if (timing == NULL) {
        ashe_io_diagnostic_add(ASHE_DIAG_RESUME_TIMING_DROPPED, 1);
    } else {
        timing->context = context;
        timing->started_ns = ashe_io_diagnostic_now_ns();
        timing->previous = ashe_io_diagnostic_resume_stack;
        ashe_io_diagnostic_resume_stack = timing;
    }
#endif
    context->previous = current_resume_context;
    context->saved_group = current_task.group;
    context->saved_slot = current_task.slot;
    context->saved_valid = current_task.valid;
    AsheIoTaskId resumed = find_frame_from_current(frame);
    if (!resumed.valid) resumed = current_task;
    context->resumed_group = resumed.group;
    context->resumed_slot = resumed.slot;
    context->resumed_valid = resumed.valid;
    current_resume_context = context;
    if (resumed.valid) {
        AsheIoQueue *queue = resumed.group;
        require_owner(queue);
        if (pthread_mutex_lock(&queue->mutex) != 0) fail();
        AsheIoSlot *entry = &queue->slots[resumed.slot];
        if (entry->state == ASHE_IO_READY) remove_ready_locked(queue, resumed.slot);
        if (entry->state == ASHE_IO_READY || entry->state == ASHE_IO_WAITING ||
            entry->state == ASHE_IO_CANCEL_REQUESTED) entry->state = ASHE_IO_RUNNING;
        current_task = resumed;
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    }
}

void ashe_io_resume_end(AsheIoResumeContext *context) {
    if (context == NULL || current_resume_context != context) fail();
    current_resume_context = context->previous;
#ifdef ASHE_IO2_DIAGNOSTICS
    AsheIoDiagnosticResume *timing = ashe_io_diagnostic_resume_stack;
    if (timing != NULL && timing->context == context) {
        ashe_io_diagnostic_resume_stack = timing->previous;
        ashe_io_diagnostic_add(ASHE_DIAG_FRAME_RESUMES, 1);
        ashe_io_diagnostic_add(ASHE_DIAG_FRAME_RESUME_NS,
                               ashe_io_diagnostic_now_ns() - timing->started_ns);
        free(timing);
    } else {
        ashe_io_diagnostic_add(ASHE_DIAG_RESUME_TIMING_DROPPED, 1);
    }
#endif
    current_task = context->saved_valid
        ? task_id(context->saved_group, context->saved_slot)
        : (AsheIoTaskId){0};
}

#ifdef ASHE_IO2_DIAGNOSTICS
uint64_t ashe_io_test_nested_resume_count(void) {
    AsheIoResumeContext outer = {0};
    AsheIoResumeContext inner = {0};
    uint64_t frame = 0;
    uint64_t before = ashe_io_runtime_diagnostic_metric(ASHE_DIAG_FRAME_RESUMES);
    ashe_io_resume_begin(&frame, &outer);
    ashe_io_resume_begin(&frame, &inner);
    ashe_io_resume_end(&inner);
    ashe_io_resume_end(&outer);
    return ashe_io_runtime_diagnostic_metric(ASHE_DIAG_FRAME_RESUMES) - before;
}
#endif

bool ashe_io_prepare_park(void *waiter_frame, void *awaited_frame) {
    AsheIoTaskId waiter = find_frame_from_current(waiter_frame);
    if (!waiter.valid) waiter = current_task;
    AsheIoTaskId awaited = find_future_task_from_current(awaited_frame);
    if (!waiter.valid || waiter.slot >= waiter.group->count) return false;
    AsheIoQueue *group = waiter.group;
    require_owner(group);
    bool waiting = false;
    if (awaited.valid && !same_task(waiter, awaited) && awaited.slot < awaited.group->count) {
        if (pthread_mutex_lock(&group->mutex) != 0) fail();
        AsheIoSlot *entry = &group->slots[waiter.slot];
        bool cancellation_pending = entry->state == ASHE_IO_CANCEL_REQUESTED;
        entry->state = ASHE_IO_WAITING;
        entry->wait_kind = ASHE_IO_WAIT_TASK;
        entry->waiting_on = awaited;
        if (pthread_cond_broadcast(&group->changed) != 0) fail();
        if (pthread_mutex_unlock(&group->mutex) != 0) fail();

        require_owner(awaited.group);
        AsheIoQueue *root = group->runtime_root;
        if (pthread_mutex_lock(&root->wake_lock) != 0) fail();
        if (pthread_mutex_lock(&awaited.group->mutex) != 0) fail();
        AsheIoSlot *awaited_entry = &awaited.group->slots[awaited.slot];
#ifdef ASHE_IO_TESTING
        if (test_prepare_await_hook != NULL)
            test_prepare_await_hook(group, awaited.group, awaited.slot);
#endif
        bool awaited_waiting = awaited_entry->state == ASHE_IO_WAITING ||
                               awaited_entry->state == ASHE_IO_CANCEL_REQUESTED;
        if (awaited_waiting) register_waiter(awaited, waiter);
        if (pthread_mutex_unlock(&awaited.group->mutex) != 0) fail();
        if (pthread_mutex_unlock(&root->wake_lock) != 0) fail();

        if (pthread_mutex_lock(&group->mutex) != 0) fail();
        entry = &group->slots[waiter.slot];
        if (awaited_waiting && entry->state == ASHE_IO_WAITING &&
            entry->wait_kind == ASHE_IO_WAIT_TASK && same_task(entry->waiting_on, awaited)) {
            entry->park_requested = true;
            waiting = true;
        } else if (entry->state == ASHE_IO_READY) {
            remove_ready_locked(group, waiter.slot);
            entry->state = ASHE_IO_RUNNING;
            entry->wait_kind = ASHE_IO_WAIT_NONE;
            entry->waiting_on = (AsheIoTaskId){0};
        } else if (entry->operation_pending) {
            entry->state = cancellation_pending ? ASHE_IO_CANCEL_REQUESTED : ASHE_IO_WAITING;
            entry->wait_kind = ASHE_IO_WAIT_OPERATION;
            entry->waiting_on = (AsheIoTaskId){0};
            entry->park_requested = true;
            waiting = true;
        } else {
            entry->state = ASHE_IO_RUNNING;
            entry->wait_kind = ASHE_IO_WAIT_NONE;
            entry->waiting_on = (AsheIoTaskId){0};
            entry->park_requested = false;
        }
        if (waiting && waiter.slot == 0) park_parent_group(group);
        if (pthread_cond_broadcast(&group->changed) != 0) fail();
        if (pthread_mutex_unlock(&group->mutex) != 0) fail();
        root_wait_task = waiting ? (awaited_waiting ? awaited : waiter) : (AsheIoTaskId){0};
        root_wait_group = NULL;
        root_wait_for_group = false;
    } else {
        if (pthread_mutex_lock(&group->mutex) != 0) fail();
        AsheIoSlot *entry = &group->slots[waiter.slot];
        if (entry->operation_pending) {
            entry->state = entry->state == ASHE_IO_CANCEL_REQUESTED
                ? ASHE_IO_CANCEL_REQUESTED : ASHE_IO_WAITING;
            entry->wait_kind = ASHE_IO_WAIT_OPERATION;
            entry->park_requested = true;
            if (waiter.slot == 0) park_parent_group(group);
            root_wait_task = waiter;
            root_wait_group = NULL;
            root_wait_for_group = false;
            waiting = true;
        } else {
            root_wait_task = (AsheIoTaskId){0};
            root_wait_group = NULL;
            root_wait_for_group = false;
        }
        if (pthread_cond_broadcast(&group->changed) != 0) fail();
        if (pthread_mutex_unlock(&group->mutex) != 0) fail();
    }
    return waiting;
}

int32_t ashe_io_wait_root(void) {
    AsheIoTaskId task = root_wait_task;
    AsheIoQueue *group = root_wait_for_group ? root_wait_group
        : (task.valid ? task.group : NULL);
    if (group == NULL) return 0;
    require_owner(group);
    if (pthread_mutex_lock(&group->mutex) != 0) fail();
    group->root_wait_calls++;
    for (;;) {
        bool ready;
        if (root_wait_for_group) ready = group->ready_count != 0 || all_complete_locked(group);
        else if (!task.valid || task.slot >= group->count) ready = true;
        else {
            enum AsheIoState state = group->slots[task.slot].state;
            ready = state == ASHE_IO_READY || state == ASHE_IO_COMPLETE ||
                    state == ASHE_IO_RUNNING;
        }
        if (ready) break;
        wait_for_sink_progress(group);
    }
    // The group's dispatcher owns ready entries; the root driver only observes the wake.
    if (pthread_mutex_unlock(&group->mutex) != 0) fail();
    return 1;
}

void ashe_io_queue_finish_frame(void *opaque, void *frame, int32_t complete) {
    AsheIoQueue *queue = opaque;
    if (queue == NULL) return;
    require_owner(queue);
    if (pthread_mutex_lock(&queue->mutex) != 0) fail();
    int32_t slot = frame_slot_locked(queue, frame);
    if (slot < 0) {
        if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
        return;
    }
    AsheIoSlot *entry = &queue->slots[slot];
    entry->poll_count++;
    if (complete != 0) {
        remove_ready_locked(queue, (uint32_t)slot);
        entry->state = ASHE_IO_COMPLETE;
        entry->wait_kind = ASHE_IO_WAIT_NONE;
        entry->waiting_on = (AsheIoTaskId){0};
        entry->cancel = NULL;
        entry->cancel_context = NULL;
    } else if (entry->state == ASHE_IO_WAITING || entry->state == ASHE_IO_CANCEL_REQUESTED) {
        entry->parked = true;
        if (entry->state == ASHE_IO_WAITING && !entry->operation_pending && !entry->waiting_on.valid)
            entry->state = ASHE_IO_READY;
    } else if (entry->state == ASHE_IO_RUNNING) {
        entry->state = ASHE_IO_READY;
        enqueue_locked(queue, (uint32_t)slot);
    }
    bool progressed = complete != 0 || entry->state == ASHE_IO_READY;
    if (pthread_cond_broadcast(&queue->changed) != 0) fail();
    if (pthread_mutex_unlock(&queue->mutex) != 0) fail();
    if (progressed) propagate_task_progress(task_id(queue, (uint32_t)slot));
}
