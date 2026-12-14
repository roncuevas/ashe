// Apply the default coupon after summing each line.
func subtotal(_ lines: [(Double, Int)]) -> Double {
    var total = 0.0
    for (unitPrice, quantity) in lines {
        total += unitPrice * Double(quantity)
    }
    return total
}

let lines: [(Double, Int)] = [(19.5, 2), (4.75, 3), (8.0, 1)]
let coupon: Double? = nil
let beforeDiscount = subtotal(lines)
let total = beforeDiscount - (coupon ?? 5.0)
print("subtotal=\(beforeDiscount)")
print("total=\(total)")
