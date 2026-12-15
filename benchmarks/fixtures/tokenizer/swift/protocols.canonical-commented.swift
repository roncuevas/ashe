// Read a required identifier through a constrained generic function.
protocol HasIdentifier {
    var id: Int { get }
}

struct User: HasIdentifier {
    let id: Int
}

func identifier<T: HasIdentifier>(_ value: T) -> Int {
    return value.id
}

let user = User(id: 42)
print("id=\(identifier(user))")
