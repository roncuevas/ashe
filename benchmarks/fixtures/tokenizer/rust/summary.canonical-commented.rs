// Compute two line items and print their combined total.
fn line_total(unit_price: f64, quantity: i32) -> f64 {
    unit_price * f64::from(quantity)
}

fn main() {
    let total = line_total(19.5, 2) + line_total(4.75, 3);
    println!("total={total}");
}
