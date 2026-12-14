# Compute two line items and print their combined total.
line_total(unit_price::Float64,quantity::Int)::Float64=unit_price*Float64(quantity)
total=line_total(19.5,2)+line_total(4.75,3);println("total=$total")
