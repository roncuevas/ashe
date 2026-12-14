-- Compute two line items and print their combined total.
local function line_total(unit_price, quantity)
  return unit_price * (quantity * 1.0)
end

local total = line_total(19.5, 2) + line_total(4.75, 3)
print("total=" .. total)
