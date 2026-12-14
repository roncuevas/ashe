# Reuse a generic identity function with integer and string arrays.
def identity(value):
    return value

numbers = identity([7, 12, 19])
words = identity(["ashe", "swift"])
print(f"first={numbers[0]},{words[0]},count={len(numbers)},{len(words)}")
