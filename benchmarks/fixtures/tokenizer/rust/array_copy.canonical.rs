fn main() {
    let original = vec![1, 2, 3];
    let mut changed = original.clone();
    changed.push(9);
    println!("original={original:?},changed={changed:?}");
}
