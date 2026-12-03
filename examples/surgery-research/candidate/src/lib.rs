/// An intentionally equivalent illustrative implementation for experimentation.
/// Equivalence is verified only for the included test inputs, not formally.
pub fn answer() -> u32 {
    let meaning = 6;
    meaning * 7
}

#[cfg(test)]
mod tests {
    #[test]
    fn answer_is_stable() {
        assert_eq!(super::answer(), 42);
    }
}
