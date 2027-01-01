"""force_order.py <generated runtime+fixture .c> <out.c>

Pauses the external producer after it has taken the registered waiter and before it
wakes it, and makes it complete only once that waiter is registered. Test copy only.
"""
import sys

source = open(sys.argv[1]).read()


def insert_before(anchor, text):
    global source
    assert source.count(anchor) == 1, anchor
    source = source.replace(anchor, text + anchor)


insert_before(
    "    (void)wake_task_waiter(task, waiter);\n",
    """    if (waiter.valid && !pthread_equal(group->owner, pthread_self())) {
        fprintf(stderr, "PAUSE producer holds waiter group %p\\n", (void *)waiter.group);
        usleep(200000);
    }
""",
)
insert_before(
    "    int cancelled = queue->slots[job->slot].state == ASHE_IO_CANCEL_REQUESTED;\n",
    """    while (job->mode == 1 && !queue->slots[job->slot].waiter.valid) {
        pthread_mutex_unlock(&queue->mutex); usleep(1000); pthread_mutex_lock(&queue->mutex);
    }
""",
)
insert_before(
    "    if (pthread_cond_destroy(&queue->changed) != 0 ||\n",
    '    fprintf(stderr, "DESTROY group %p\\n", (void *)queue);\n',
)
open(sys.argv[2], "w").write("#include <stdio.h>\n#include <unistd.h>\n" + source)
