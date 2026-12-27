/*
 * Compiled ahead of the IO runtime so the async external-wakeup fixture can
 * observe the runtime's root wait without changing the runtime. The runtime
 * increments `root_wait_calls` and sleeps without signalling `changed`.
 */
#include <pthread.h>

int fixture_cond_wait(pthread_cond_t *cond, pthread_mutex_t *mutex);
int fixture_mutex_lock(pthread_mutex_t *mutex);
#define pthread_cond_wait(cond, mutex) fixture_cond_wait(cond, mutex)
#define pthread_mutex_lock(mutex) fixture_mutex_lock(mutex)
