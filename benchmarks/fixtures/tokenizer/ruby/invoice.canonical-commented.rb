# Apply the default coupon after summing each line.
def subtotal(lines)
  lines.sum { |unit_price, quantity| unit_price * quantity }
end

lines = [[19.5, 2], [4.75, 3], [8.0, 1]]
coupon = nil
before_discount = subtotal(lines)
total = before_discount - (coupon || 5.0)
puts "subtotal=#{before_discount}"
puts "total=#{total}"
