"""Bounded model of leaving a taskgroup: every child state up to three children.

It models the order of cleanup actions, not the compiler or the runtime. Cancelling
drives a child to completion, as the cancel helper does.
"""

from itertools import product


def release(child):
    """The owner-flag guarded drop of a child: cancel, then destroy."""
    return [("cancel", child), ("destroy", child), ("clear", child)]


def sequence(order, children):
    drops = [("if_owned", child, release(child)) for child in children]
    teardown = []
    for child in children:
        teardown += [("cancel", child), ("if_owned", child, release(child))]
    finish = [("finish_queue", None)]
    if order == "break_today":
        return drops + teardown + finish
    if order in ("return_today", "candidate"):
        return teardown + finish + drops
    if order == "no_destroy":
        return [("cancel", child) for child in children] + finish
    if order == "no_cancel":
        return [("destroy", child) for child in children] + finish
    raise ValueError(order)


def run(order, initial):
    done = [state == "completed" for state in initial]
    destroyed = [False] * len(initial)
    owned = [True] * len(initial)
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
            # Today's teardown releases every child before finishing the queue.
            broken.add("I5 queue finished before its children")
    if not all(destroyed):
        broken.add("I4 child never destroyed")
    return broken


def violations(order):
    found = set()
    for count in (1, 2, 3):
        for initial in product(("suspended", "completed"), repeat=count):
            found |= run(order, initial)
    return sorted(found)


if __name__ == "__main__":
    expected = {
        "break_today": ["I1 use after destroy"],
        "return_today": [],
        "candidate": [],
        "no_destroy": ["I4 child never destroyed"],
        "no_cancel": ["I3 destroyed before completion"],
    }
    results = {order: violations(order) for order in expected}
    for order, found in results.items():
        print(f"{order}: {found or 'no violation'}")
    assert results == expected
