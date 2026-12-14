// Reuse a generic identity function with integer and string arrays.
fn identity<T>(value: T) -> T {
    value
}

fn main() {
    let numbers = identity(vec![7, 12, 19]);
    let words = identity(vec![String::from("ashe"), String::from("swift")]);
    println!("first={},{},count={},{}", numbers[0], words[0], numbers.len(), words.len());
}
