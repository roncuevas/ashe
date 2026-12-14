func identity<T>(_ value: T) -> T {
    return value
}

let numbers = identity([7, 12, 19])
let words = identity(["ashe", "swift"])
print("first=\(numbers[0]),\(words[0]),count=\(numbers.count),\(words.count)")
