-- Apply the default coupon after summing each line.
local function subtotal(lines)
    local total = 0.0
    for _, line in ipairs(lines) do
        total = total + line[1] * line[2]
    end
    return total
end

local lines = {{19.5, 2}, {4.75, 3}, {8.0, 1}}
local coupon = nil
local beforeDiscount = subtotal(lines)
local total = beforeDiscount - (coupon or 5.0)
print("subtotal=" .. beforeDiscount)
print("total=" .. total)
