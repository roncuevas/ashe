# Reuse a generic identity function with integer and string arrays.
identity_value(value) = value

numbers = identity_value([7, 12, 19])
words = identity_value(["ashe", "swift"])
println("first=$(numbers[1]),$(words[1]),count=$(length(numbers)),$(length(words))")
