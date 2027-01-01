/// The method that a message key becomes: `cartItems`, `cart.items` and
/// `cart-items` are all `cart_items`. `None` if no method can have the name.
#[must_use]
pub fn method_name(key: &str) -> Option<String> {
    let mut name = String::with_capacity(key.len() + 4);
    let mut after_lower = false;
    for character in key.chars() {
        match character {
            '.' | '-' | '_' | ' ' => {
                name.push('_');
                after_lower = false;
            }
            _ if character.is_ascii_uppercase() => {
                if after_lower {
                    name.push('_');
                }
                name.push(character.to_ascii_lowercase());
                after_lower = false;
            }
            _ if character.is_ascii_alphanumeric() => {
                name.push(character);
                after_lower = true;
            }
            _ => return None,
        }
    }
    let starts_well = name.starts_with(|first: char| first.is_ascii_alphabetic());
    starts_well.then_some(name)
}
