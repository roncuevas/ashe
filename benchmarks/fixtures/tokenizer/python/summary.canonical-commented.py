# Compute two line items and print their combined total.
def line_total(unit_price: float, quantity: int) -> float:
    return unit_price * float(quantity)

total = line_total(19.5, 2) + line_total(4.75, 3)
print(f"total={total}")
