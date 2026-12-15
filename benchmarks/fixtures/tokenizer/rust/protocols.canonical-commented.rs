// Read a required identifier through a trait-constrained generic function.
trait HasIdentifier {
    fn id(&self) -> i64;
}

struct User {
    id: i64,
}

impl HasIdentifier for User {
    fn id(&self) -> i64 {
        self.id
    }
}

fn identifier<T: HasIdentifier>(value: &T) -> i64 {
    value.id()
}

fn main() {
    let user = User { id: 42 };
    println!("id={}", identifier(&user));
}
