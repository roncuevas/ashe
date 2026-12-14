// Reuse a generic identity function with integer and string arrays.
fun <T> identity(value: T): T {
    return value
}

fun main() {
    val numbers = identity(listOf(7, 12, 19))
    val words = identity(listOf("ashe", "swift"))
    println("first=${numbers[0]},${words[0]},count=${numbers.size},${words.size}")
}
