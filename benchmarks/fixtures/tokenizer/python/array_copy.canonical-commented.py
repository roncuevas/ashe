# Append to a copied array and preserve the original value.
original = [1, 2, 3]
changed = original.copy()
changed.append(9)
print(f"original={original},changed={changed}")
