// Apply the default coupon after summing each line.
fun subtotal(lines: List<Pair<Double, Int>>): Double {
    var total = 0.0
    for ((unitPrice, quantity) in lines) {
        total += unitPrice * quantity
    }
    return total
}

fun main() {
    val lines = listOf(19.5 to 2, 4.75 to 3, 8.0 to 1)
    val coupon: Double? = null
    val beforeDiscount = subtotal(lines)
    val total = beforeDiscount - (coupon ?: 5.0)
    println("subtotal=$beforeDiscount")
    println("total=$total")
}
