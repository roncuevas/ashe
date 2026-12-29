"""Bounded model of leaving a taskgroup: every child state up to three children.

It models the order of cleanup actions, not the compiler or the runtime. Cancelling
drives a child to completion, as the cancel helper does.
"""

from itertools import product


def release(child):
    """`emit_drop_binding` of a child: flag cleared, cancelled, then destroyed."""
    return ("if_owned", child, [("clear", child), ("cancel", child), ("destroy", child)])


def sequence(order, children):
    drops = [release(child) for child in children]
    # `emit_taskgroup_exit_cleanup`: the guarded release of every child.
    teardown = [release(child) for child in children]
    unguarded = []
    for child in children:
        unguarded += [("cancel", child), release(child)]
    finish = [("finish_queue", None)]
    orders = {
        "break_before": drops + unguarded + finish,
        "return_before": unguarded + finish + drops,
        "now": teardown + finish + drops,
        # Negative controls: the guarded release with one step missing.
        "no_destroy": [("if_owned", c, [("cancel", c)]) for c in children] + finish,
        "no_cancel": [("if_owned", c, [("destroy", c)]) for c in children] + finish,
    }
    return orders[order]


def run(order, initial):
    # "released": the child's owner was consumed before the exit.
    done = [state != "suspended" for state in initial]
    destroyed = [state == "released" for state in initial]
    owned = [state != "released" for state in initial]
    broken = set()
    queue = list(sequence(order, range(len(initial))))
    while queue:
        action, child, *rest = queue.pop(0)
        if action == "if_owned":
            if owned[child]:
                queue = rest[0] + queue
        elif action == "cancel":
            if destroyed[child]:
                broken.add("I1 use after destroy")
            done[child] = True
        elif action == "destroy":
            if destroyed[child]:
                broken.add("I2 destroyed twice")
            if not done[child]:
                broken.add("I3 destroyed before completion")
            destroyed[child] = True
        elif action == "clear":
            owned[child] = False
        elif action == "finish_queue" and not all(destroyed) and order != "no_destroy":
            broken.add("I5 queue finished before its children")
    if not all(destroyed):
        broken.add("I4 child never destroyed")
    return broken


def violations(order, states=("suspended", "completed", "released")):
    found = set()
    for count in (1, 2, 3):
        for initial in product(states, repeat=count):
            found |= run(order, initial)
    return sorted(found)


if __name__ == "__main__":
    expected = {
        "break_before": ["I1 use after destroy"],
        "return_before": ["I1 use after destroy"],
        "now": [],
        "no_destroy": ["I4 child never destroyed"],
        "no_cancel": ["I3 destroyed before completion"],
    }
    results = {order: violations(order) for order in expected}
    for order, found in results.items():
        print(f"{order}: {found or 'no violation'}")
    assert results == expected
    assert violations("return_before", ("suspended", "completed")) == []
