// Append to a copied array and preserve the original value.
fun main() {
    val original = listOf(1, 2, 3)
    val changed = original.toMutableList()
    changed.add(9)
    println("original=$original,changed=$changed")
}
