# Append to a copied array and preserve the original value.
original = [1, 2, 3]
changed = copy(original)
push!(changed, 9)
println("original=$(original),changed=$(changed)")
