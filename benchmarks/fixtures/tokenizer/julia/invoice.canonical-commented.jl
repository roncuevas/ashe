# Apply the default coupon after summing each line.
function subtotal(lines)
    total = 0.0
    for (unit_price, quantity) in lines
        total += unit_price * quantity
    end
    total
end

lines = [(19.5, 2), (4.75, 3), (8.0, 1)]
coupon = nothing
before_discount = subtotal(lines)
total = before_discount - something(coupon, 5.0)
println("subtotal=$before_discount")
println("total=$total")
