use std::io::Write;

use serde::{Serialize, ser::Impossible};

use crate::{Error, ErrorCode, error::Result};

/// Controls how JSON5 property names are rendered.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PropertyNameStyle {
    /// Omit quotes for property names that are valid JSON5 identifiers.
    #[default]
    PreferUnquoted,
    /// Always emit property names as double-quoted strings.
    DoubleQuoted,
}

/// Serialization options for JSON5 output.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SerializerOptions {
    property_name_style: PropertyNameStyle,
}

impl SerializerOptions {
    /// Creates a new set of serializer options.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            property_name_style: PropertyNameStyle::PreferUnquoted,
        }
    }

    /// Sets how property names are rendered.
    #[must_use]
    pub const fn property_name_style(mut self, style: PropertyNameStyle) -> Self {
        self.property_name_style = style;
        self
    }
}

/// Serialize a type implementing [`Serialize`] to a JSON5 string.
///
/// # Example
/// ```
/// use serde_derive::Serialize;
///
/// #[derive(Serialize)]
/// struct Config<'a> {
///     foo: u32,
///     bar: &'a str,
/// }
///
/// let config = Config {
///     foo: 42,
///     bar: "baz",
/// };
///
/// assert_eq!(&json5::to_string(&config)?, "{
///   foo: 42,
///   bar: \"baz\",
/// }");
/// # Ok::<(), json5::Error>(())
/// ```
///
/// # Errors
/// Fails if we can't express `T` in JSON5 (e.g. we try to serialize an object key without an
/// obvious string representation).
pub fn to_string<T: Serialize>(value: &T) -> Result<String> {
    to_string_with_options(value, SerializerOptions::new())
}

/// Serialize a type implementing [`Serialize`] to a JSON5 string using the given options.
///
/// # Errors
/// Fails if we can't express `T` in JSON5 (e.g. we try to serialize an object key without an
/// obvious string representation).
pub fn to_string_with_options<T: Serialize>(
    value: &T,
    options: SerializerOptions,
) -> Result<String> {
    let mut w = Vec::new();
    to_writer_with_options(&mut w, value, options)?;
    #[expect(clippy::missing_panics_doc)]
    Ok(String::from_utf8(w).expect("we only write valid UTF-8"))
}

/// Serialize a type implementing [`Serialize`] to JSON5 and write it to the given writer.
///
/// # Errors
/// Fails if we can't express `T` in JSON5 (e.g. we try to serialize an object key without an
/// obvious string representation) or if there's an error writing to the writer.
pub fn to_writer<T: Serialize, W: Write>(w: W, value: &T) -> Result<()> {
    to_writer_with_options(w, value, SerializerOptions::new())
}

/// Serialize a type implementing [`Serialize`] to JSON5 using the given options and write it to the
/// provided writer.
///
/// # Errors
/// Fails if we can't express `T` in JSON5 (e.g. we try to serialize an object key without an
/// obvious string representation) or if there's an error writing to the writer.
pub fn to_writer_with_options<T: Serialize, W: Write>(
    w: W,
    value: &T,
    options: SerializerOptions,
) -> Result<()> {
    value.serialize(&mut Serializer::with_options(w, options))
}

/// A serializer that knows how to serialize types implementing [`Serialize`] as JSON5.
pub struct Serializer<W: Write> {
    w: W,
    depth: usize,
    options: SerializerOptions,
}

impl<W: Write> Serializer<W> {
    pub fn new(w: W) -> Self {
        Self::with_options(w, SerializerOptions::new())
    }

    pub fn with_options(w: W, options: SerializerOptions) -> Self {
        Self {
            w,
            depth: 0,
            options,
        }
    }

    fn serialize_str_with_delimiter(&mut self, delimiter: char, value: &str) -> Result<()> {
        write!(self.w, "{delimiter}")?;
        for c in value.chars() {
            match crate::char::escape(delimiter, c) {
                Some(escaped) => write!(self.w, "{escaped}")?,
                None => write!(self.w, "{c}")?,
            }
        }
        write!(self.w, "{delimiter}")?;
        Ok(())
    }

    fn serialize_str_auto(&mut self, value: &str) -> Result<()> {
        let delimiter = if value.contains('"') && !value.contains('\'') {
            '\''
        } else {
            '"'
        };
        self.serialize_str_with_delimiter(delimiter, value)
    }
}

macro_rules! serialize_display {
    ($method:ident, $type:ty) => {
        fn $method(self, v: $type) -> Result<Self::Ok> {
            write!(self.w, "{v}").map_err(Into::into)
        }
    };
}

macro_rules! serialize_float {
    ($method:ident, $type:ty) => {
        fn $method(self, v: $type) -> Result<Self::Ok> {
            match (v.is_nan(), v.is_infinite(), v.is_sign_negative()) {
                (true, false, false) => write!(self.w, "NaN"),
                (true, false, true) => write!(self.w, "-NaN"),
                (false, true, false) => write!(self.w, "Infinity"),
                (false, true, true) => write!(self.w, "-Infinity"),
                _ => write!(self.w, "{v}"),
            }
            .map_err(Into::into)
        }
    };
}

impl<'a, W: Write> serde::ser::Serializer for &'a mut Serializer<W> {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = SerializeCollection<'a, W>;
    type SerializeTuple = SerializeCollection<'a, W>;
    type SerializeTupleStruct = SerializeCollection<'a, W>;
    type SerializeTupleVariant = SerializeCollection<'a, W>;
    type SerializeMap = SerializeCollection<'a, W>;
    type SerializeStruct = SerializeCollection<'a, W>;
    type SerializeStructVariant = SerializeCollection<'a, W>;

    serialize_display!(serialize_bool, bool);
    serialize_display!(serialize_u8, u8);
    serialize_display!(serialize_u16, u16);
    serialize_display!(serialize_u32, u32);
    serialize_display!(serialize_u64, u64);
    serialize_display!(serialize_u128, u128);
    serialize_display!(serialize_i8, i8);
    serialize_display!(serialize_i16, i16);
    serialize_display!(serialize_i32, i32);
    serialize_display!(serialize_i64, i64);
    serialize_display!(serialize_i128, i128);
    serialize_float!(serialize_f32, f32);
    serialize_float!(serialize_f64, f64);

    fn serialize_char(self, v: char) -> Result<Self::Ok> {
        let mut buffer = [0; 4];
        self.serialize_str_auto(v.encode_utf8(&mut buffer))
    }

    fn serialize_str(self, v: &str) -> Result<Self::Ok> {
        self.serialize_str_auto(v)
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok> {
        write!(self.w, "\"")?;
        for b in v {
            write!(self.w, "{b:02x}")?;
        }
        write!(self.w, "\"")?;
        Ok(())
    }

    fn serialize_none(self) -> Result<Self::Ok> {
        self.serialize_unit()
    }

    fn serialize_some<T>(self, v: &T) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        v.serialize(self)
    }

    fn serialize_unit(self) -> Result<Self::Ok> {
        write!(self.w, "null").map_err(Into::into)
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Self::Ok> {
        self.serialize_str(variant)
    }

    fn serialize_newtype_struct<T>(self, _: &'static str, v: &T) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        v.serialize(self)
    }

    fn serialize_newtype_variant<T>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        v: &T,
    ) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        write!(self.w, "{{")?;
        self.depth += 1;
        write!(self.w, "\n{:indent$}", "", indent = self.depth * 2)?;
        MapKey::new(self).serialize_str(variant)?;
        write!(self.w, ": ")?;
        v.serialize(&mut *self)?;
        self.depth -= 1;
        write!(self.w, ",\n{:indent$}}}", "", indent = self.depth * 2)?;
        Ok(())
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq> {
        write!(self.w, "[")?;
        self.depth += 1;
        Ok(SerializeCollection::new(self))
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        write!(self.w, "{{")?;
        self.depth += 1;
        write!(self.w, "\n{:indent$}", "", indent = self.depth * 2)?;
        MapKey::new(self).serialize_str(variant)?;
        write!(self.w, ": ")?;
        self.serialize_seq(Some(len))
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap> {
        write!(self.w, "{{")?;
        self.depth += 1;
        Ok(SerializeCollection::new(self))
    }

    fn serialize_struct(self, _: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        self.serialize_map(Some(len))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        write!(self.w, "{{")?;
        self.depth += 1;
        write!(self.w, "\n{:indent$}", "", indent = self.depth * 2)?;
        MapKey::new(self).serialize_str(variant)?;
        write!(self.w, ": ")?;
        self.serialize_map(Some(len))
    }
}

pub struct SerializeCollection<'a, W: Write> {
    ser: &'a mut Serializer<W>,
    empty: bool,
}

impl<'a, W: Write> SerializeCollection<'a, W> {
    fn new(ser: &'a mut Serializer<W>) -> Self {
        Self { ser, empty: true }
    }

    fn close(&mut self, delimiter: char) -> Result<()> {
        self.ser.depth -= 1;
        if self.empty {
            write!(self.ser.w, "{delimiter}")?;
        } else {
            write!(
                self.ser.w,
                "\n{:indent$}{delimiter}",
                "",
                indent = self.ser.depth * 2
            )?;
        }
        Ok(())
    }
}

impl<W: Write> serde::ser::SerializeSeq for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        self.empty = false;
        write!(self.ser.w, "\n{:indent$}", "", indent = self.ser.depth * 2)?;
        value.serialize(&mut *self.ser)?;
        write!(self.ser.w, ",")?;
        Ok(())
    }

    fn end(mut self) -> Result<Self::Ok> {
        self.close(']')
    }
}

impl<W: Write> serde::ser::SerializeTuple for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Self::Ok> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<W: Write> serde::ser::SerializeTupleStruct for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Self::Ok> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<W: Write> serde::ser::SerializeTupleVariant for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }

    fn end(mut self) -> Result<Self::Ok> {
        self.close(']')?;
        self.ser.depth -= 1;
        write!(
            self.ser.w,
            ",\n{:indent$}}}",
            "",
            indent = self.ser.depth * 2
        )?;
        Ok(())
    }
}

impl<W: Write> serde::ser::SerializeMap for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_key<T>(&mut self, key: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        self.empty = false;
        write!(self.ser.w, "\n{:indent$}", "", indent = self.ser.depth * 2)?;
        key.serialize(MapKey::new(self.ser))?;
        write!(self.ser.w, ": ")?;
        Ok(())
    }

    fn serialize_value<T>(&mut self, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(&mut *self.ser)?;
        write!(self.ser.w, ",")?;
        Ok(())
    }

    fn end(mut self) -> Result<Self::Ok> {
        self.close('}')
    }
}

impl<W: Write> serde::ser::SerializeStruct for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeMap::serialize_entry(self, key, value)
    }

    fn end(self) -> Result<Self::Ok> {
        serde::ser::SerializeMap::end(self)
    }
}

impl<W: Write> serde::ser::SerializeStructVariant for SerializeCollection<'_, W> {
    type Ok = ();
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        serde::ser::SerializeMap::serialize_entry(self, key, value)
    }

    fn end(mut self) -> Result<Self::Ok> {
        self.close('}')?;
        self.ser.depth -= 1;
        write!(
            self.ser.w,
            ",\n{:indent$}}}",
            "",
            indent = self.ser.depth * 2
        )?;
        Ok(())
    }
}

macro_rules! serialize_quoted {
    ($method:ident, $type:ty) => {
        fn $method(self, v: $type) -> Result<Self::Ok> {
            write!(self.ser.w, "\"")?;
            self.ser.$method(v)?;
            write!(self.ser.w, "\"")?;
            Ok(())
        }
    };
}

struct MapKey<'a, W: Write> {
    ser: &'a mut Serializer<W>,
}

impl<'a, W: Write> MapKey<'a, W> {
    fn new(ser: &'a mut Serializer<W>) -> Self {
        Self { ser }
    }
}

impl<W: Write> serde::ser::Serializer for MapKey<'_, W> {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Impossible<(), Error>;
    type SerializeTuple = Impossible<(), Error>;
    type SerializeTupleStruct = Impossible<(), Error>;
    type SerializeTupleVariant = Impossible<(), Error>;
    type SerializeMap = Impossible<(), Error>;
    type SerializeStruct = Impossible<(), Error>;
    type SerializeStructVariant = Impossible<(), Error>;

    serialize_quoted!(serialize_u8, u8);
    serialize_quoted!(serialize_u16, u16);
    serialize_quoted!(serialize_u32, u32);
    serialize_quoted!(serialize_u64, u64);
    serialize_quoted!(serialize_u128, u128);
    serialize_quoted!(serialize_i8, i8);
    serialize_quoted!(serialize_i16, i16);
    serialize_quoted!(serialize_i32, i32);
    serialize_quoted!(serialize_i64, i64);
    serialize_quoted!(serialize_i128, i128);
    serialize_quoted!(serialize_f32, f32);
    serialize_quoted!(serialize_f64, f64);

    fn serialize_bool(self, v: bool) -> Result<Self::Ok> {
        if self.ser.options.property_name_style == PropertyNameStyle::DoubleQuoted {
            self.ser
                .serialize_str_with_delimiter('"', if v { "true" } else { "false" })
        } else {
            self.ser.serialize_bool(v)
        }
    }

    fn serialize_char(self, v: char) -> Result<Self::Ok> {
        if self.ser.options.property_name_style == PropertyNameStyle::DoubleQuoted {
            let mut buffer = [0; 4];
            self.ser
                .serialize_str_with_delimiter('"', v.encode_utf8(&mut buffer))
        } else if crate::char::is_json5_identifier_start(v) {
            write!(self.ser.w, "{v}")?;
            Ok(())
        } else {
            self.ser.serialize_char(v)
        }
    }

    fn serialize_str(self, v: &str) -> Result<Self::Ok> {
        if self.ser.options.property_name_style == PropertyNameStyle::DoubleQuoted {
            self.ser.serialize_str_with_delimiter('"', v)
        } else {
            let mut chars = v.chars();
            if let Some(first) = chars.next()
                && crate::char::is_json5_identifier_start(first)
                && chars.all(crate::char::is_json5_identifier)
            {
                write!(self.ser.w, "{v}")?;
                Ok(())
            } else {
                self.ser.serialize_str(v)
            }
        }
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Self::Ok> {
        self.serialize_str(variant)
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok> {
        self.ser.serialize_bytes(v)
    }

    fn serialize_some<T>(self, v: &T) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        self.ser.serialize_some(v)
    }

    fn serialize_unit(self) -> Result<Self::Ok> {
        self.ser.serialize_unit()
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<Self::Ok> {
        self.ser.serialize_unit_struct(name)
    }

    fn serialize_newtype_struct<T>(self, _: &'static str, value: &T) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_none(self) -> Result<Self::Ok> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_newtype_variant<T>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<Self::Ok>
    where
        T: ?Sized + Serialize,
    {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct> {
        Err(Error::new(ErrorCode::InvalidKey))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(Error::new(ErrorCode::InvalidKey))
    }
}
