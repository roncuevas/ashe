// Compute two line items and print their combined total.
fun lineTotal(unitPrice: Double, quantity: Int): Double {
    return unitPrice * quantity.toDouble()
}

fun main() {
    val total = lineTotal(19.5, 2) + lineTotal(4.75, 3)
    println("total=$total")
}
