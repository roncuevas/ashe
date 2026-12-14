// Compute two line items and print their combined total.
func lineTotal(_ unitPrice: Double, _ quantity: Int) -> Double {
    return unitPrice * Double(quantity)
}

let total = lineTotal(19.5, 2) + lineTotal(4.75, 3)
print("total=\(total)")
