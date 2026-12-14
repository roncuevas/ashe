# Compute two line items and print their combined total.
def line_total(unit_price, quantity)
  unit_price * quantity.to_f
end

total = line_total(19.5, 2) + line_total(4.75, 3)
puts("total=#{total}")
