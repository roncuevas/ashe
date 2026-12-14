// Apply the default coupon after summing each line.
fn subtotal(lines: &[(f64, i64)]) -> f64 {
    lines
        .iter()
        .map(|(unit_price, quantity)| unit_price * (*quantity as f64))
        .sum()
}

fn main() {
    let lines = [(19.5, 2), (4.75, 3), (8.0, 1)];
    let coupon: Option<f64> = None;
    let before_discount = subtotal(&lines);
    let total = before_discount - coupon.unwrap_or(5.0);
    println!("subtotal={before_discount}");
    println!("total={total}");
}
