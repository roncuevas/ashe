// Read a required identifier through a constrained generic function.
interface HasIdentifier {
    val id: Int
}

data class User(override val id: Int) : HasIdentifier

fun <T : HasIdentifier> identifier(value: T): Int {
    return value.id
}

fun main() {
    val user = User(id = 42)
    println("id=${identifier(user)}")
}
