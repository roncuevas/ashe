# Apply the default coupon after summing each line.
def subtotal(lines: list[tuple[float, int]]) -> float:
    total = 0.0
    for unit_price, quantity in lines:
        total += unit_price * quantity
    return total


lines = [(19.5, 2), (4.75, 3), (8.0, 1)]
coupon: float | None = None
before_discount = subtotal(lines)
total = before_discount - (coupon if coupon is not None else 5.0)
print(f"subtotal={before_discount}")
print(f"total={total}")
