//    Copyright 2018 Manuel Reinhardt
//
//    Licensed under the Apache License, Version 2.0 (the "License");
//    you may not use this file except in compliance with the License.
//    You may obtain a copy of the License at
//
//        http://www.apache.org/licenses/LICENSE-2.0
//
//    Unless required by applicable law or agreed to in writing, software
//    distributed under the License is distributed on an "AS IS" BASIS,
//    WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//    See the License for the specific language governing permissions and
//    limitations under the License.

//! Streams (ISO 32000-1, 7.3.8): a dictionary followed by a sequence of bytes.
//!
//! `Stream<D>` is a stream whose dictionary has the type `D`, a struct that derives
//! `PdfDictionary` (or `PdfFormat`). `Length` and `Filter` are written by the stream itself, so
//! they always match the data. Streams are indirect objects only: they implement
//! `IndirectObject`, but not `PdfFormat`, and are referred to with `IndirectReference<Stream<D>>`.

use std::fmt;
use std::io::{BufWriter, Cursor, Error, Result, Write};

use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate as lemon_pdf;
use crate::object::{Formatter, IndirectObject, PdfDictionary};
use lemon_pdf_derive::PdfFormat;

/// How hard Flate works to make the data smaller: a bigger effort is slower for a smaller file.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
pub enum FlateLevel {
    /// The fastest, for the biggest output.
    Fast,
    /// zlib's default (level 6).
    #[default]
    Default,
    /// The smallest output, which is slow (level 9).
    Best,
}

impl FlateLevel {
    fn compression(self) -> Compression {
        match self {
            FlateLevel::Fast => Compression::fast(),
            FlateLevel::Default => Compression::default(),
            FlateLevel::Best => Compression::best(),
        }
    }
}

/// The ways lemon_pdf can encode stream data.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum StreamFilter {
    Deflate(FlateLevel),
}

/// The filters (ISO 32000-1, 7.4) that decode the data of a stream.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PdfFormat)]
pub enum Filter {
    /// zlib/deflate compressed data.
    FlateDecode,
    /// A JPEG file.
    DCTDecode,
    /// Data that is encoded as ASCII characters (base 85), the outermost encoding of a stream in a
    /// file that may only have ASCII bytes.
    ASCII85Decode,
}

impl From<StreamFilter> for Filter {
    fn from(filter: StreamFilter) -> Filter {
        match filter {
            StreamFilter::Deflate(_) => Filter::FlateDecode,
        }
    }
}

#[derive(Debug)]
enum StreamEncoderType {
    Identity(Cursor<Vec<u8>>),
    Deflate(BufWriter<ZlibEncoder<Cursor<Vec<u8>>>>),
}

/// Encodes the data of a stream while it is written. Turn it into a stream with
/// `Stream::from_encoder`.
#[derive(Debug)]
pub struct StreamEncoder {
    enc_type: StreamEncoderType,
}

impl StreamEncoder {
    pub fn new(filter: Option<StreamFilter>) -> Self {
        let enc_type = match filter {
            None => StreamEncoderType::Identity(Cursor::new(Vec::new())),
            Some(StreamFilter::Deflate(level)) => StreamEncoderType::Deflate(BufWriter::with_capacity(
                32 * 1024,
                ZlibEncoder::new(Cursor::new(Vec::new()), level.compression()),
            )),
        };
        StreamEncoder { enc_type }
    }

    /// The encoded bytes and the filter that decodes them.
    fn finish(self) -> Result<(Vec<u8>, Option<Filter>)> {
        Ok(match self.enc_type {
            StreamEncoderType::Identity(enc) => (enc.into_inner(), None),
            StreamEncoderType::Deflate(enc) => {
                let encoder = enc
                    .into_inner()
                    .map_err(|err| Error::other(err.to_string()))?;
                (encoder.finish()?.into_inner(), Some(Filter::FlateDecode))
            }
        })
    }
}

impl Write for StreamEncoder {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        match self.enc_type {
            StreamEncoderType::Identity(ref mut enc) => enc.write(buf),
            StreamEncoderType::Deflate(ref mut enc) => enc.write(buf),
        }
    }

    fn flush(&mut self) -> Result<()> {
        match self.enc_type {
            StreamEncoderType::Identity(ref mut enc) => enc.flush(),
            StreamEncoderType::Deflate(ref mut enc) => enc.flush(),
        }
    }
}

/// A stream with a dictionary of type `D`.
pub struct Stream<D> {
    /// The entries of the stream dictionary, except `Length` and `Filter`.
    pub dict: D,
    filter: Option<Filter>,
    bytes: Vec<u8>,
    /// Written as it is even in a file that may only have ASCII bytes (the metadata of PDF/A).
    keep_unfiltered: bool,
}

impl<D> Stream<D> {
    /// A stream with unencoded data.
    pub fn new(dict: D, bytes: Vec<u8>) -> Self {
        Stream {
            dict,
            filter: None,
            bytes,
            keep_unfiltered: false,
        }
    }

    /// A stream with the data compressed with Flate.
    pub fn deflated(dict: D, bytes: &[u8]) -> Result<Self> {
        Self::deflated_with(dict, bytes, FlateLevel::Default)
    }

    /// A stream with the data compressed with Flate at `level`.
    pub fn deflated_with(dict: D, bytes: &[u8], level: FlateLevel) -> Result<Self> {
        let mut encoder = ZlibEncoder::new(Vec::new(), level.compression());
        encoder.write_all(bytes)?;
        Ok(Stream {
            dict,
            filter: Some(Filter::FlateDecode),
            bytes: encoder.finish()?,
            keep_unfiltered: false,
        })
    }

    /// A stream with data that is already encoded with `filter`, like a JPEG file
    /// (`Filter::DCTDecode`).
    pub fn with_encoded_data(dict: D, filter: Filter, bytes: Vec<u8>) -> Self {
        Stream {
            dict,
            filter: Some(filter),
            bytes,
            keep_unfiltered: false,
        }
    }

    /// A stream with the data written to `encoder`.
    pub fn from_encoder(dict: D, encoder: StreamEncoder) -> Result<Self> {
        let (bytes, filter) = encoder.finish()?;
        Ok(Stream {
            dict,
            filter,
            bytes,
            keep_unfiltered: false,
        })
    }

    /// The stream is written as it is even if the file may only have ASCII bytes: for data that
    /// has to be readable as it is, and is ASCII already.
    pub(crate) fn keep_unfiltered(mut self) -> Self {
        self.keep_unfiltered = true;
        self
    }

    /// The (encoded) data of the stream.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn filter(&self) -> Option<Filter> {
        self.filter
    }
}

impl<D: fmt::Debug> fmt::Debug for Stream<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("dict", &self.dict)
            .field("filter", &self.filter)
            .field("length", &self.bytes.len())
            .finish()
    }
}

impl<D: PdfDictionary + fmt::Debug> IndirectObject for Stream<D> {
    const IS_STREAM: bool = true;

    fn write_indirect(&self, f: &mut Formatter) -> Result<()> {
        // in a file that may only have ASCII bytes the data is encoded in base 85 on top of the
        // filter that it has (which `DecodeParms` of the dictionary knows, see `Formatter::ascii`)
        let ascii = f.ascii && !self.keep_unfiltered;
        let encoded;
        let bytes = if ascii {
            encoded = ascii85_encode(&self.bytes);
            &encoded
        } else {
            &self.bytes
        };
        let mut dict = self.dict.write_entries(f.format_dictionary());
        match (&self.filter, ascii) {
            (Some(filter), true) => dict = dict.key_value("Filter", &[Filter::ASCII85Decode, *filter]),
            (None, true) => dict = dict.key_value("Filter", &Filter::ASCII85Decode),
            (Some(filter), false) => dict = dict.key_value("Filter", filter),
            (None, false) => {}
        }
        dict.key_value("Length", &bytes.len()).finish()?;
        write!(f, "\nstream\n")?;
        f.write_all(bytes)?;
        write!(f, "\nendstream")
    }
}

/// How many encoded characters of a line of ASCII85 data.
const ASCII85_LINE: usize = 75;

/// The data in base 85 (ISO 32000-1, 7.4.3), ending with `~>`, in lines of at most 75 characters.
/// (The shortcut `z` for four zero bytes is not used.)
pub(crate) fn ascii85_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 * 5 + data.len() / 60 + 8);
    let mut column = 0;
    let mut push = |out: &mut Vec<u8>, byte: u8| {
        if column == ASCII85_LINE {
            out.push(b'\n');
            column = 0;
        }
        out.push(byte);
        column += 1;
    };
    for chunk in data.chunks(4) {
        let mut group = [0u8; 4];
        group[..chunk.len()].copy_from_slice(chunk);
        let mut value = u32::from_be_bytes(group);
        let mut digits = [0u8; 5];
        for digit in digits.iter_mut().rev() {
            *digit = (value % 85) as u8 + b'!';
            value /= 85;
        }
        // a last group of n bytes has n + 1 characters
        for &digit in &digits[..chunk.len() + 1] {
            push(&mut out, digit);
        }
    }
    out.extend_from_slice(b"~>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::Dictionary;
    use crate::object::Name;

    fn written(object: &impl IndirectObject) -> Vec<u8> {
        let mut buffer = Vec::new();
        object
            .write_indirect(&mut Formatter::new(&mut buffer))
            .unwrap();
        buffer
    }

    #[test]
    fn length_and_filter_are_written() {
        let mut dict = Dictionary::new();
        dict.insert("Type".to_owned(), Box::new(Name::from("Test")));
        let stream = Stream::new(dict, b"abc".to_vec());
        assert_eq!(
            written(&stream),
            b"<< /Type /Test\n/Length 3\n>>\nstream\nabc\nendstream".to_vec()
        );

        let stream = Stream::with_encoded_data(Dictionary::new(), Filter::DCTDecode, vec![1, 2]);
        assert_eq!(
            written(&stream),
            b"<< /Filter /DCTDecode\n/Length 2\n>>\nstream\n\x01\x02\nendstream".to_vec()
        );
    }

    #[test]
    fn ascii85_matches_the_known_encodings() {
        // from the Adobe specification and the usual test strings
        assert_eq!(ascii85_encode(b""), b"~>".to_vec());
        assert_eq!(ascii85_encode(b"Man "), b"9jqo^~>".to_vec());
        assert_eq!(ascii85_encode(b"Man is distinguished"), b"9jqo^BlbD-BleB1DJ+*+F(f,q~>".to_vec());
        // a short last group
        assert_eq!(ascii85_encode(b"M"), b"9`~>".to_vec());
        assert_eq!(ascii85_encode(b"Ma"), b"9jn~>".to_vec());
        assert_eq!(ascii85_encode(b"Man"), b"9jqo~>".to_vec());
        assert_eq!(ascii85_encode(&[0, 0, 0, 0]), b"!!!!!~>".to_vec());
        assert_eq!(ascii85_encode(&[255; 4]), b"s8W-!~>".to_vec());
    }

    #[test]
    fn ascii85_lines_are_short_and_decode_back() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 256) as u8).collect();
        let encoded = ascii85_encode(&data);
        assert!(encoded.is_ascii());
        assert!(encoded.split(|b| *b == b'\n').all(|line| line.len() <= 77));
        assert_eq!(ascii85_decode(&encoded), data);
    }

    /// A decoder for the tests.
    fn ascii85_decode(encoded: &[u8]) -> Vec<u8> {
        let digits: Vec<u8> = encoded
            .iter()
            .copied()
            .take_while(|b| *b != b'~')
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        let mut out = Vec::new();
        for chunk in digits.chunks(5) {
            let mut value = 0u64;
            for i in 0..5 {
                value = value * 85 + u64::from(chunk.get(i).map_or(84, |d| d - b'!'));
            }
            out.extend_from_slice(&(value as u32).to_be_bytes()[..chunk.len() - 1]);
        }
        out
    }

    #[test]
    fn streams_are_base_85_encoded_in_ascii_files() {
        let stream = Stream::new(Dictionary::new(), b"Man ".to_vec());
        let mut buffer = Vec::new();
        stream.write_indirect(&mut Formatter::new(&mut buffer).with_ascii(true)).unwrap();
        assert_eq!(
            String::from_utf8(buffer).unwrap(),
            "<< /Filter /ASCII85Decode\n/Length 7\n>>\nstream\n9jqo^~>\nendstream"
        );
        // and on top of the filter that the stream has
        let stream = Stream::with_encoded_data(Dictionary::new(), Filter::DCTDecode, vec![0, 0, 0, 0]);
        let mut buffer = Vec::new();
        stream.write_indirect(&mut Formatter::new(&mut buffer).with_ascii(true)).unwrap();
        assert!(String::from_utf8(buffer).unwrap().starts_with("<< /Filter [ /ASCII85Decode /DCTDecode ]\n/Length 7"));
        // unless it has to stay as it is
        let stream = Stream::new(Dictionary::new(), b"x".to_vec()).keep_unfiltered();
        let mut buffer = Vec::new();
        stream.write_indirect(&mut Formatter::new(&mut buffer).with_ascii(true)).unwrap();
        assert_eq!(buffer, b"<< /Length 1\n>>\nstream\nx\nendstream".to_vec());
    }

    #[test]
    fn encoder_output_round_trips() {
        let mut encoder = StreamEncoder::new(Some(StreamFilter::Deflate(FlateLevel::Default)));
        encoder.write_all(b"hello hello hello").unwrap();
        let stream = Stream::from_encoder(Dictionary::new(), encoder).unwrap();
        assert_eq!(stream.filter(), Some(Filter::FlateDecode));
        let mut decoded = Vec::new();
        std::io::Read::read_to_end(
            &mut flate2::read::ZlibDecoder::new(stream.bytes()),
            &mut decoded,
        )
        .unwrap();
        assert_eq!(decoded, b"hello hello hello");
    }
}
