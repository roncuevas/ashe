original = [1, 2, 3]
changed = copy(original)
push!(changed, 9)
println("original=$(original),changed=$(changed)")
