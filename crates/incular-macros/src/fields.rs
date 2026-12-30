use syn::{Data, DeriveInput, Error, Field, Fields, Result, Token, punctuated::Punctuated};

/// The fields of a struct that `derive` can take apart. The errors say what to
/// write instead, such as `example`.
pub(crate) fn named_fields<'a>(
    input: &'a DeriveInput,
    derive: &str,
    example: &str,
) -> Result<&'a Punctuated<Field, Token![,]>> {
    let name = &input.ident;
    let fields = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) if !fields.named.is_empty() => &fields.named,
            _ => {
                return Err(Error::new_spanned(
                    name,
                    format!(
                        "`{derive}` needs named fields, such as {example}: each becomes a signal"
                    ),
                ));
            }
        },
        Data::Enum(_) | Data::Union(_) => {
            return Err(Error::new_spanned(
                name,
                format!(
                    "`{derive}` needs a struct; put this type in a field of one, or in a `Signal`"
                ),
            ));
        }
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            format!("`{derive}` does not support generic structs; use concrete field types"),
        ));
    }
    Ok(fields)
}
