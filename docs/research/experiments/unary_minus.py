#!/usr/bin/env python3
"""Compare -(a op b) with (-a) op b for every pair of 8-bit integers.

Division and remainder truncate toward zero. None stands for a trap.
"""
LOW, HIGH = -128, 127


def checked(value):
    return value if LOW <= value <= HIGH else None


def negate(value):
    return None if value is None else checked(-value)


def divide(a, b):
    if b == 0:
        return None
    quotient = abs(a) // abs(b)
    return checked(quotient if (a < 0) == (b < 0) else -quotient)


def remainder(a, b):
    if b == 0 or divide(a, b) is None:
        return None
    return a - b * divide(a, b)


for name, operation in (("*", lambda a, b: checked(a * b)), ("/", divide), ("%", remainder)):
    different = only_current = only_proposed = 0
    for a in range(LOW, HIGH + 1):
        for b in range(LOW, HIGH + 1):
            current = negate(operation(a, b))
            left = negate(a)
            proposed = None if left is None else operation(left, b)
            if current is None and proposed is not None:
                only_current += 1
            elif proposed is None and current is not None:
                only_proposed += 1
                assert a == LOW
            elif current != proposed:
                different += 1
    print(f"{name}: different values {different}, only -(a{name}b) traps {only_current}, only (-a){name}b traps {only_proposed}")
