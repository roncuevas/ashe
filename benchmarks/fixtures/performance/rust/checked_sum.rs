fn sum(limit: i64) -> Result<i64, ()> {
    let mut index = 0_i64;
    let mut total = 0_i64;
    while index < limit {
        total = total.checked_add(index).ok_or(())?;
        index = index.checked_add(1).ok_or(())?;
    }
    Ok(total)
}

fn main() {
    println!("{}", sum(100_000_000).expect("sum overflowed"));
}
