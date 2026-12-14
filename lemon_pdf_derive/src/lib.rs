use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    parse_quote, Attribute, Data, DataEnum, DataStruct, DeriveInput, Error, Fields, FieldsNamed,
    FieldsUnnamed, Ident, Lit, LitBool, LitStr, Path, Result, Token, Type, TypePath,
};

/// Derives `PdfFormat`: the type is written as a direct object.
///
/// - Structs with named fields are written as dictionaries. They also get an implementation of
///   `PdfDictionary`, so they can be flattened into other dictionaries.
/// - Newtype structs are written as their field, or with `#[array]` as an array of a name and
///   their field (`[/Name field]`, like the colour space `[/ICCBased stream]`).
/// - Enums are written as the value of their variant. Unit variants are written as names;
///   every other variant must have exactly one field, so that every value is one PDF object.
///
/// Struct attributes:
/// - `#[rename("Name")]`: the value of the `/Type` key (default: the struct name).
/// - `#[array]`: for a newtype struct, which is written as `[/Name field]` with the name of
///   `#[rename("Name")]` (required).
/// - `#[omit_type(true)]`: don't write a `/Type` key.
/// - `#[constant(Key = "Value")]`: write the fixed entry `/Key /Value` after `/Type`, for example
///   `#[constant(Subtype = "Link")]`. A number is written as a number: `#[constant(FunctionType
///   = 2)]` gives `/FunctionType 2`, and a boolean as one: `#[constant(Locked = true)]` gives
///   `/Locked true`. Can be repeated.
///
/// Field attributes:
/// - `#[rename("Key")]`: the dictionary key (default: the field name in PascalCase).
/// - `#[skip_if("path")]` or `#[skip_if(path)]`: don't write the entry if `path(&field)` is true.
///   Fields of type `Option<T>` are skipped when they are `None` without this attribute.
/// - `#[flatten]`: write the entries of the field (a `PdfDictionary`) into this dictionary.
/// - `#[requires(Feature::Name)]` (can be repeated): the dictionary has the feature if the entry
///   is written (an `Option` that is `Some`, or a field that is not skipped). The object is not
///   written, and `write` is an error of the conformance rules of the document, if its version
///   or standard does not allow the feature: `f = f.has(feature)` before the entry is written.
///
/// Variant attributes:
/// - `#[rename("Name")]`: the name that a unit variant is written as (default: the variant name,
///   as it is spelled).
/// - `#[requires(Feature::Name)]` (can be repeated): as for fields: the value has the feature
///   (the enum is written as this variant).
///
/// Enum attributes:
/// - `#[indirect_variants]`: implement `From<IndirectReference<Variant>>` for
///   `IndirectReference<Enum>`, so that a reference to a variant can be used where a reference
///   to the enum is expected.
/// - `#[requires(Feature::Name)]` (can be repeated): the value has the feature, whatever the
///   variant (a type that is only of a newer version).
#[proc_macro_derive(
    PdfFormat,
    attributes(rename, skip_if, omit_type, constant, flatten, indirect_variants, array, requires)
)]
pub fn pdf_format_derive(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand(input, expand_pdf_format)
}

/// Parses the input, expands it, and turns an error into a compile error at its span.
fn expand(
    input: proc_macro::TokenStream,
    expand: fn(&DeriveInput) -> Result<TokenStream>,
) -> proc_macro::TokenStream {
    syn::parse::<DeriveInput>(input)
        .and_then(|ast| expand(&ast))
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand_pdf_format(ast: &DeriveInput) -> Result<TokenStream> {
    Ok(match &ast.data {
        Data::Struct(DataStruct {
            fields: Fields::Named(fields),
            ..
        }) => {
            let dictionary = impl_pdf_dictionary(ast, fields)?;
            let format = impl_header(
                ast,
                quote!(lemon_pdf::PdfFormat),
                quote!(lemon_pdf::PdfFormat),
            );
            quote! {
                #dictionary
                #format {
                    fn write(&self, f: &mut lemon_pdf::object::Formatter) -> std::io::Result<()> {
                        lemon_pdf::object::PdfDictionary::write_entries(self, f.format_dictionary())
                            .finish()
                    }
                }
            }
        }
        Data::Struct(DataStruct {
            fields: Fields::Unnamed(FieldsUnnamed { unnamed, .. }),
            ..
        }) if unnamed.len() == 1 => {
            let format = impl_header(
                ast,
                quote!(lemon_pdf::PdfFormat),
                quote!(lemon_pdf::PdfFormat),
            );
            let attr = parse_attributes(&ast.attrs)?;
            if attr.array {
                let name = attr.rename.ok_or_else(|| {
                    Error::new(
                        ast.ident.span(),
                        "#[array] needs the name of the array: `#[rename(\"Name\")]`",
                    )
                })?;
                quote! {
                    #format {
                        fn write(&self, f: &mut lemon_pdf::object::Formatter) -> std::io::Result<()> {
                            f.format_array()
                                .value(&lemon_pdf::object::Name::from(#name))
                                .value(&self.0)
                                .finish()
                        }
                    }
                }
            } else {
                quote! {
                    #format {
                        fn write(&self, f: &mut lemon_pdf::object::Formatter) -> std::io::Result<()> {
                            lemon_pdf::PdfFormat::write(&self.0, f)
                        }
                    }
                }
            }
        }
        Data::Enum(data) => impl_enum_pdf_format(ast, data)?,
        _ => {
            return Err(Error::new(
                ast.ident.span(),
                "#[derive(PdfFormat)] can only be applied to structs with named fields, newtype \
                 structs and enums",
            ))
        }
    })
}

/// Derives `PdfDictionary` for a struct with named fields: the entries of a dictionary that is
/// not a complete direct object on its own, like the dictionary of a stream
/// (`Stream<YourStruct>`). Takes the same attributes as `#[derive(PdfFormat)]`.
#[proc_macro_derive(
    PdfDictionary,
    attributes(rename, skip_if, omit_type, constant, flatten, requires)
)]
pub fn pdf_dictionary_derive(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand(input, |ast| match &ast.data {
        Data::Struct(DataStruct {
            fields: Fields::Named(fields),
            ..
        }) => impl_pdf_dictionary(ast, fields),
        _ => Err(Error::new(
            ast.ident.span(),
            "#[derive(PdfDictionary)] can only be applied to structs with named fields",
        )),
    })
}

/// Derives `IndirectObject` for an enum whose variants have one field each, all of them
/// streams (or all of them direct objects). Use it for enums of streams, like the kinds of
/// XObjects; enums of direct objects derive `PdfFormat` instead. Takes `#[indirect_variants]`.
#[proc_macro_derive(IndirectObject, attributes(indirect_variants))]
pub fn indirect_object_derive(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand(input, expand_indirect_object)
}

fn expand_indirect_object(ast: &DeriveInput) -> Result<TokenStream> {
    let data = match &ast.data {
        Data::Enum(data) => data,
        _ => {
            return Err(Error::new(
                ast.ident.span(),
                "#[derive(IndirectObject)] can only be applied to enums",
            ))
        }
    };
    if !ast.generics.params.is_empty() {
        return Err(Error::new(
            ast.generics.span(),
            "#[derive(IndirectObject)] does not support generic enums",
        ));
    }
    let name = &ast.ident;
    let variants = single_field_variants(name, data, "IndirectObject")?;
    let types: Vec<&Type> = variants.iter().map(|(_, ty)| *ty).collect();
    let first = types.first().ok_or_else(|| {
        Error::new(name.span(), "#[derive(IndirectObject)] needs at least one variant")
    })?;
    let arms = variants.iter().map(|(ident, _)| {
        quote! { #name::#ident(value) => lemon_pdf::object::IndirectObject::write_indirect(value, f) }
    });
    let message = format!(
        "the variants of `{}` must either all be streams or all be direct objects",
        name
    );
    let conversions = reference_conversions(ast, &variants)?;
    let assertions = types.iter().map(|ty| {
        quote! {
            assert!(
                <#ty as lemon_pdf::object::IndirectObject>::IS_STREAM
                    == <#first as lemon_pdf::object::IndirectObject>::IS_STREAM,
                #message
            );
        }
    });
    Ok(quote! {
        impl lemon_pdf::object::IndirectObject for #name {
            const IS_STREAM: bool = <#first as lemon_pdf::object::IndirectObject>::IS_STREAM;

            fn write_indirect(&self, f: &mut lemon_pdf::object::Formatter) -> std::io::Result<()> {
                match self {
                    #(#arms),*
                }
            }
        }

        const _: () = {
            #(#assertions)*
        };

        #conversions
    })
}

/// `impl<T: bound> trait_path for Name<T>`: every type parameter gets the bound.
fn impl_header(ast: &DeriveInput, trait_path: TokenStream, bound: TokenStream) -> TokenStream {
    let name = &ast.ident;
    let mut generics = ast.generics.clone();
    for param in generics.type_params_mut() {
        param.bounds.push(parse_quote!(#bound));
    }
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    quote! { impl #impl_generics #trait_path for #name #type_generics #where_clause }
}

/// `font_b_box` as `FontBBox`: the parts of a name, separated by anything that is not a letter or
/// a digit, with the first letter of each in upper case. The rest of a part is left as it is, so
/// that the name of a type (`CIDSet`) stays what it is.
fn to_pascal_case(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .flat_map(|part| {
            let mut chars = part.chars();
            let first = chars.next().into_iter().flat_map(char::to_uppercase);
            first.chain(chars)
        })
        .collect()
}

fn is_option(ty: &Type) -> bool {
    match ty {
        Type::Path(TypePath { qself: None, path }) => path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "Option"),
        _ => false,
    }
}

fn impl_pdf_dictionary(ast: &DeriveInput, fields: &FieldsNamed) -> Result<TokenStream> {
    let name = &ast.ident;
    let attr = parse_attributes(&ast.attrs)?;

    let entries = fields.named.iter().map(|field| -> Result<TokenStream> {
        let field_attr = parse_attributes(&field.attrs)?;
        let ident = field.ident.as_ref().unwrap();
        let key = field_attr
            .rename
            .clone()
            .unwrap_or_else(|| to_pascal_case(&ident.to_string()));
        let requires = field_attr
            .requires
            .iter()
            .map(|feature| quote! { f = f.has(#feature); });
        let entry = if field_attr.flatten {
            quote! {
                #(#requires)*
                f = lemon_pdf::object::PdfDictionary::write_entries(&self.#ident, f);
            }
        } else if is_option(&field.ty) {
            quote! {
                if let Some(value) = &self.#ident {
                    #(#requires)*
                    f = f.key_value(#key, value);
                }
            }
        } else {
            quote! {
                #(#requires)*
                f = f.key_value(#key, &self.#ident);
            }
        };
        Ok(match field_attr.skip_if {
            Some(skip_if) => quote! {
                if !#skip_if(&self.#ident) {
                    #entry
                }
            },
            None => entry,
        })
    });
    let entries = entries.collect::<Result<Vec<_>>>()?;

    let type_key = if attr.omit_type {
        quote! {}
    } else {
        let type_name = attr
            .rename
            .clone()
            .unwrap_or_else(|| to_pascal_case(&name.to_string()));
        quote! { f = f.key_value("Type", &lemon_pdf::object::Name::from_static(#type_name)); }
    };
    let requires = attr.requires.iter().map(|feature| quote! { f = f.has(#feature); });
    let constants = attr.constants.iter().map(|(key, value)| match value {
        ConstantValue::Name(value) => {
            quote! { f = f.key_value(#key, &lemon_pdf::object::Name::from_static(#value)); }
        }
        ConstantValue::Integer(value) => {
            quote! { f = f.key_value(#key, &#value); }
        }
        ConstantValue::Boolean(value) => {
            quote! { f = f.key_value(#key, &#value); }
        }
    });

    let header = impl_header(
        ast,
        quote!(lemon_pdf::object::PdfDictionary),
        quote!(lemon_pdf::PdfFormat),
    );
    Ok(quote! {
        #header {
            #[allow(unused_mut)]
            fn write_entries<'a, 'b>(
                &self,
                mut f: lemon_pdf::object::DictionaryFormatter<'a, 'b>,
            ) -> lemon_pdf::object::DictionaryFormatter<'a, 'b> {
                #(#requires)*
                #type_key
                #(#constants)*
                #(#entries)*
                f
            }
        }
    })
}

/// The variants (name and the type of the field) of an enum whose variants all have exactly one
/// unnamed field.
fn single_field_variants<'a>(
    name: &Ident,
    data: &'a DataEnum,
    derive: &str,
) -> Result<Vec<(&'a Ident, &'a Type)>> {
    data.variants
        .iter()
        .map(|variant| match &variant.fields {
            Fields::Unnamed(FieldsUnnamed { unnamed, .. }) if unnamed.len() == 1 => {
                Ok((&variant.ident, &unnamed.first().unwrap().ty))
            }
            _ => Err(Error::new(
                variant.span(),
                format!(
                    "#[derive({})]: the variant `{}::{}` must have exactly one unnamed field",
                    derive, name, variant.ident
                ),
            )),
        })
        .collect()
}

/// `From<IndirectReference<Variant>> for IndirectReference<Enum>` for every variant, if the enum
/// has the `#[indirect_variants]` attribute.
fn reference_conversions(ast: &DeriveInput, variants: &[(&Ident, &Type)]) -> Result<TokenStream> {
    if !parse_attributes(&ast.attrs)?.indirect_variants {
        return Ok(quote! {});
    }
    if !ast.generics.params.is_empty() {
        return Err(Error::new(
            ast.generics.span(),
            "#[indirect_variants] does not support generic enums",
        ));
    }
    let name = &ast.ident;
    let conversions = variants.iter().map(|(_, ty)| {
        quote! {
            impl From<lemon_pdf::object::IndirectReference<#ty>>
                for lemon_pdf::object::IndirectReference<#name>
            {
                fn from(reference: lemon_pdf::object::IndirectReference<#ty>) -> Self {
                    reference.convert()
                }
            }
        }
    });
    Ok(quote! { #(#conversions)* })
}

fn impl_enum_pdf_format(ast: &DeriveInput, data: &DataEnum) -> Result<TokenStream> {
    let name = &ast.ident;
    let mut with_field = Vec::new();
    let mut arms: Vec<TokenStream> = Vec::new();
    for variant in &data.variants {
        let ident = &variant.ident;
        match &variant.fields {
            Fields::Unit => {
                let variant_attr = parse_attributes(&variant.attrs)?;
                let variant_name = variant_attr.rename.unwrap_or_else(|| ident.to_string());
                let requires: Vec<_> = variant_attr.requires.iter().map(|feature| quote! { f.require(#feature)?; }).collect();
                arms.push(quote! {
                    #name::#ident => {
                        #(#requires)*
                        lemon_pdf::object::write_name(f, #variant_name)
                    }
                });
            }
            Fields::Unnamed(FieldsUnnamed { unnamed, .. }) if unnamed.len() == 1 => {
                with_field.push((ident, &unnamed.first().unwrap().ty));
                let requires: Vec<_> = parse_attributes(&variant.attrs)?
                    .requires
                    .iter()
                    .map(|feature| quote! { f.require(#feature)?; })
                    .collect();
                arms.push(quote! {
                    #name::#ident(value) => {
                        #(#requires)*
                        lemon_pdf::PdfFormat::write(value, f)
                    }
                });
            }
            _ => {
                return Err(Error::new(
                    variant.span(),
                    format!(
                        "#[derive(PdfFormat)]: the variant `{}::{}` must be a unit variant or have \
                         exactly one unnamed field, so that it is written as one PDF object",
                        name, ident
                    ),
                ))
            }
        }
    }
    if parse_attributes(&ast.attrs)?.indirect_variants && with_field.len() != arms.len() {
        return Err(Error::new(
            ast.ident.span(),
            "#[indirect_variants] requires every variant to have one field",
        ));
    }
    let ast_attr = parse_attributes(&ast.attrs)?;
    let conversions = reference_conversions(ast, &with_field)?;
    let requires: Vec<_> = ast_attr.requires.iter().map(|feature| quote! { f.require(#feature)?; }).collect();
    let header = impl_header(
        ast,
        quote!(lemon_pdf::PdfFormat),
        quote!(lemon_pdf::PdfFormat),
    );
    Ok(quote! {
        #header {
            fn write(&self, f: &mut lemon_pdf::object::Formatter) -> std::io::Result<()> {
                #(#requires)*
                match self {
                    #(#arms),*
                }
            }
        }

        #conversions
    })
}

#[derive(Default)]
struct StructAttr {
    omit_type: bool,
    flatten: bool,
    array: bool,
    indirect_variants: bool,
    rename: Option<String>,
    skip_if: Option<Path>,
    constants: Vec<(String, ConstantValue)>,
    requires: Vec<Path>,
}

/// The value of a `#[constant(...)]` entry.
enum ConstantValue {
    Name(String),
    Integer(i64),
    Boolean(bool),
}

/// Parses the attributes of this derive. A malformed attribute is an error at the attribute;
/// attributes of other derives and macros are left alone.
fn parse_attributes(attributes: &[Attribute]) -> Result<StructAttr> {
    let mut result = StructAttr::default();
    for attribute in attributes {
        let Some(name) = attribute.path().get_ident().map(Ident::to_string) else {
            continue;
        };
        match name.as_str() {
            "rename" => result.rename = Some(attribute.parse_args::<LitStr>()?.value()),
            "omit_type" => result.omit_type = attribute.parse_args::<LitBool>()?.value,
            "flatten" => {
                attribute.meta.require_path_only()?;
                result.flatten = true;
            }
            "array" => {
                attribute.meta.require_path_only()?;
                result.array = true;
            }
            "indirect_variants" => {
                attribute.meta.require_path_only()?;
                result.indirect_variants = true;
            }
            // `skip_if("Vec::is_empty")` or `skip_if(Vec::is_empty)`
            "skip_if" => result.skip_if = Some(attribute.parse_args::<PathOrString>()?.0),
            // `requires(Feature::AssociatedFiles)` (the path is written out where it is used)
            "requires" => result.requires.push(attribute.parse_args::<Path>()?),
            "constant" => {
                let entries =
                    attribute.parse_args_with(Punctuated::<Constant, Token![,]>::parse_terminated)?;
                result.constants.extend(entries.into_iter().map(|constant| (constant.key, constant.value)));
            }
            _ => {}
        }
    }
    Ok(result)
}

/// `some::path` or `"some::path"`
struct PathOrString(Path);

impl Parse for PathOrString {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.peek(LitStr) {
            input.parse::<LitStr>()?.parse().map(PathOrString)
        } else {
            input.parse().map(PathOrString)
        }
    }
}

/// `Key = "Value"` or `Key = 1`
struct Constant {
    key: String,
    value: ConstantValue,
}

impl Parse for Constant {
    fn parse(input: ParseStream) -> Result<Self> {
        let key: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        let value = match input.parse::<Lit>()? {
            Lit::Str(value) => ConstantValue::Name(value.value()),
            Lit::Int(value) => ConstantValue::Integer(value.base10_parse()?),
            Lit::Bool(value) => ConstantValue::Boolean(value.value),
            other => {
                return Err(Error::new(
                    other.span(),
                    "expected `#[constant(Key = \"Value\")]`, `#[constant(Key = 1)]` or `#[constant(Key = true)]`",
                ))
            }
        };
        Ok(Constant { key: key.to_string(), value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attributes(source: &str) -> Result<StructAttr> {
        let ast: DeriveInput = syn::parse_str(&format!("{source} struct S;")).unwrap();
        parse_attributes(&ast.attrs)
    }

    #[test]
    fn names_are_made_pascal_case() {
        assert_eq!(to_pascal_case("font_b_box"), "FontBBox");
        assert_eq!(to_pascal_case("stem_v"), "StemV");
        assert_eq!(to_pascal_case("Times-BoldItalic"), "TimesBoldItalic");
        assert_eq!(to_pascal_case("CIDSet"), "CIDSet");
        assert_eq!(to_pascal_case("ExtGState"), "ExtGState");
        assert_eq!(to_pascal_case("dw2"), "Dw2");
        assert_eq!(to_pascal_case("_x__y_"), "XY");
    }

    #[test]
    fn the_attributes_are_read() {
        let attr = attributes(
            "#[rename(\"Foo\")] #[omit_type(true)] #[constant(Subtype = \"Link\", FunctionType = 2)] \
             #[skip_if(Vec::is_empty)]",
        )
        .unwrap();
        assert_eq!(attr.rename.as_deref(), Some("Foo"));
        assert!(attr.omit_type);
        assert_eq!(attr.constants.len(), 2);
        assert!(matches!(attr.constants[1].1, ConstantValue::Integer(2)));
        assert!(attr.skip_if.is_some());
        let with_bool = attributes("#[constant(Locked = true, Unsecure = false)]").unwrap();
        assert!(matches!(with_bool.constants[0].1, ConstantValue::Boolean(true)));
        assert!(matches!(with_bool.constants[1].1, ConstantValue::Boolean(false)));
        let quoted = attributes("#[skip_if(\"Vec::is_empty\")]").unwrap();
        assert!(quoted.skip_if.is_some());
        let requires = attributes("#[requires(Feature::AssociatedFiles)] #[requires(Feature::StructureNamespaces)]").unwrap();
        assert_eq!(requires.requires.len(), 2);
        assert!(attributes(r#"#[requires("Feature")]"#).is_err());
    }

    #[test]
    fn other_attributes_are_ignored() {
        let attr = attributes("#[derive(Debug)] #[doc = \"x\"] #[serde(rename = \"y\")]").unwrap();
        assert!(attr.rename.is_none());
    }

    #[test]
    fn malformed_attributes_are_errors() {
        for bad in [
            "#[rename(1)]",
            "#[rename]",
            "#[flatten(true)]",
            "#[omit_type(\"yes\")]",
            "#[constant(Key)]",
            "#[constant(Key = 1.5)]",
        ] {
            assert!(attributes(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn generics_get_the_bound_on_every_type_parameter() {
        let ast: DeriveInput = syn::parse_str("struct S<'a, T, const N: usize>(&'a T);").unwrap();
        let header = impl_header(&ast, quote!(Tr), quote!(Bound)).to_string();
        assert!(header.contains("T : Bound"), "{header}");
        assert!(header.contains("'a"), "{header}");
        assert!(header.contains("const N : usize"), "{header}");
    }

    #[test]
    fn a_bad_enum_variant_is_an_error_with_its_name() {
        let ast: DeriveInput = syn::parse_str("enum E { A, B(u8, u8) }").unwrap();
        let error = expand_pdf_format(&ast).unwrap_err().to_string();
        assert!(error.contains("E::B"), "{error}");
    }
}
