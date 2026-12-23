#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

extern uint64_t ashe_io_sink_create(void);
extern uint64_t ashe_io_sink_group_create(uint64_t);
extern uint64_t ashe_io_sink_operation_register(uint64_t, uint64_t, uint32_t, uint32_t);
extern uint64_t ashe_io_sink_operation_handle(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_poll_or_register(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_complete(uint64_t, uint64_t);
extern uint64_t ashe_io_sink_next_event(uint64_t);
extern int32_t ashe_io_sink_take_event(uint64_t, uint64_t);
extern int32_t ashe_io_sink_operation_retire(uint64_t, uint64_t);
extern int32_t ashe_io_sink_group_destroy(uint64_t, uint64_t);
extern int32_t ashe_io_sink_close(uint64_t);
extern int32_t ashe_io_wake_handle_release(uint64_t);
extern int32_t ashe_io_tokio_timer_start(uint64_t, uint64_t);
#ifdef ASHE_IO2_DIAGNOSTICS
extern uint64_t ashe_io_test_nested_resume_count(void);
#endif

enum { SINKS = 2, ROUNDS = 8 };
#define CHECK_STAGE(condition, code) do { if (!(condition)) return (code); } while (0)

int64_t fixture_tokio_multi_sink_stress(void) {
    alarm(15);
#ifdef ASHE_IO2_DIAGNOSTICS
    CHECK_STAGE(ashe_io_test_nested_resume_count() == 2, 99);
#endif
    for (uint32_t round = 1; round <= ROUNDS; ++round) {
        uint64_t owners[SINKS];
        uint64_t groups[SINKS];
        uint64_t operations[SINKS];
        uint64_t handles[SINKS];
        for (size_t index = 0; index < SINKS; ++index) {
            owners[index] = ashe_io_sink_create();
            CHECK_STAGE(owners[index] != 0, (int64_t)(round * 100 + 1));
            groups[index] = ashe_io_sink_group_create(owners[index]);
            operations[index] = ashe_io_sink_operation_register(
                owners[index], groups[index], (uint32_t)index, round);
            CHECK_STAGE(groups[index] != 0, (int64_t)(round * 100 + 2));
            CHECK_STAGE(operations[index] != 0, (int64_t)(round * 100 + 3));
            CHECK_STAGE(ashe_io_sink_operation_poll_or_register(owners[index], operations[index]) == 7,
                        (int64_t)(round * 100 + 4));
            handles[index] = ashe_io_sink_operation_handle(owners[index], operations[index]);
            CHECK_STAGE(handles[index] != 0, (int64_t)(round * 100 + 5));
            CHECK_STAGE(ashe_io_tokio_timer_start(handles[index], 20) == 0,
                        (int64_t)(round * 100 + 6));
        }
        for (size_t index = 0; index < SINKS; ++index) {
            CHECK_STAGE(ashe_io_sink_next_event(owners[index]) == operations[index],
                        (int64_t)(round * 100 + 7));
            CHECK_STAGE(ashe_io_sink_take_event(owners[index], operations[index]) == 1,
                        (int64_t)(round * 100 + 8));
            CHECK_STAGE(ashe_io_sink_operation_complete(owners[index], operations[index]) == 0,
                        (int64_t)(round * 100 + 9));
            CHECK_STAGE(ashe_io_sink_next_event(owners[index]) == operations[index],
                        (int64_t)(round * 100 + 10));
            CHECK_STAGE(ashe_io_sink_take_event(owners[index], operations[index]) == 2,
                        (int64_t)(round * 100 + 11));
            CHECK_STAGE(ashe_io_sink_operation_retire(owners[index], operations[index]) == 0,
                        (int64_t)(round * 100 + 12));
            CHECK_STAGE(ashe_io_wake_handle_release(handles[index]) == 0,
                        (int64_t)(round * 100 + 13));
            CHECK_STAGE(ashe_io_sink_group_destroy(owners[index], groups[index]) == 0,
                        (int64_t)(round * 100 + 14));
            CHECK_STAGE(ashe_io_sink_close(owners[index]) == 0,
                        (int64_t)(round * 100 + 15));
        }
    }
    alarm(0);
    return 1;
}
