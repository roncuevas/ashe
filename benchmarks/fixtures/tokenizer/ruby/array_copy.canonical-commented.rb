# Append to a copied array and preserve the original value.
original = [1, 2, 3]
changed = original.dup
changed << 9
puts "original=#{original.inspect},changed=#{changed.inspect}"
