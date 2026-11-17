//! CD-Text encoding (Red Book / MMC-3 Annex J).
//!
//! CD-Text lives in the R-W subchannel of the lead-in as a cyclic sequence
//! of 18-byte *packs*:
//!
//! ```text
//! [0] pack type   0x80 title … 0x8F size information
//! [1] track       track of the first character in this pack (0 = album)
//! [2] sequence    running pack number within the block
//! [3] block/pos   bits 4-6 block number, bits 0-3 characters of the current
//!                 string that are in earlier packs (max. 15)
//! [4..16]         12 payload bytes
//! [16..18]        CRC-16 CCITT (inverted), big-endian
//! ```
//!
//! Text packs carry the null-terminated strings album, track 1 … track N one
//! after another. Only block 0 (one language, ISO 8859-1) is written.

/// One 18-byte CD-Text pack.
pub type Pack = [u8; 18];

const TITLE: u8 = 0x80;
const PERFORMER: u8 = 0x81;
const SONGWRITER: u8 = 0x82;
const COMPOSER: u8 = 0x83;
const ARRANGER: u8 = 0x84;
const MESSAGE: u8 = 0x85;
const DISC_ID: u8 = 0x86;
const GENRE: u8 = 0x87;
const UPC_ISRC: u8 = 0x8E;
const SIZE_INFO: u8 = 0x8F;

/// Max. packs per block (sequence numbers are one byte; the spec allows 253
/// text packs + 3 size-information packs).
pub const MAX_PACKS: usize = 256;

/// EBU language code written into the size information (0x09 = English).
const LANGUAGE_ENGLISH: u8 = 0x09;

/// Standard CD-Text genre codes (index = code).
pub const GENRES: [&str; 29] = [
    "",
    "Not defined",
    "Adult Contemporary",
    "Alternative Rock",
    "Children's Music",
    "Classical",
    "Contemporary Christian",
    "Country",
    "Dance",
    "Easy Listening",
    "Erotic",
    "Folk",
    "Gospel",
    "Hip Hop",
    "Jazz",
    "Latin",
    "Musical",
    "New Age",
    "Opera",
    "Operetta",
    "Pop Music",
    "Rap",
    "Reggae",
    "Rock Music",
    "Rhythm & Blues",
    "Sound Effects",
    "Soundtrack",
    "Spoken Word",
    "World Music",
];

/// Genre code for a free-text genre (e.g. from an ID3 tag); 0 = none.
pub fn genre_code(text: &str) -> u16 {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() {
        return 0;
    }
    let aliases: &[(&str, u16)] = &[
        ("pop", 20),
        ("rock", 23),
        ("hip-hop", 13),
        ("hiphop", 13),
        ("r&b", 24),
        ("rnb", 24),
        ("children", 4),
        ("kids", 4),
        ("world", 28),
        ("christian", 6),
        ("alternative", 3),
        ("electronic", 8),
        ("techno", 8),
        ("house", 8),
        ("audiobook", 27),
        ("speech", 27),
        ("podcast", 27),
        ("ost", 26),
    ];
    if let Some(i) = GENRES
        .iter()
        .position(|g| !g.is_empty() && g.to_ascii_lowercase() == t)
    {
        return i as u16;
    }
    aliases
        .iter()
        .find(|(a, _)| *a == t)
        .map(|(_, c)| *c)
        .unwrap_or(1)
}

/// Text fields that exist for the album and for every track.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextFields {
    pub title: String,
    pub performer: String,
    pub songwriter: String,
    pub composer: String,
    pub arranger: String,
    pub message: String,
}

impl TextFields {
    fn get(&self, pack_type: u8) -> &str {
        match pack_type {
            TITLE => &self.title,
            PERFORMER => &self.performer,
            SONGWRITER => &self.songwriter,
            COMPOSER => &self.composer,
            ARRANGER => &self.arranger,
            _ => &self.message,
        }
    }
}

/// Everything that goes into the CD-Text of a disc.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CdTextInfo {
    pub album: TextFields,
    /// One entry per track, in disc order.
    pub tracks: Vec<TextFields>,
    /// Genre code (see [`GENRES`]) and supplementary genre text.
    pub genre: Option<(u16, String)>,
    /// Catalogue number of the publisher (pack 0x86).
    pub disc_id: String,
    /// UPC/EAN of the album (13 digits) – also written as MCN.
    pub upc_ean: String,
    /// ISRC per track (empty = none).
    pub isrc: Vec<String>,
    /// First track number on the disc (normally 1).
    pub first_track: u8,
}

/// ISO 8859-1 bytes of `s`; characters outside Latin-1 become `?`, a few
/// common typographic ones are mapped to ASCII.
pub fn latin1(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => b'\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => b'"',
            '\u{2013}' | '\u{2014}' | '\u{2212}' => b'-',
            '\u{2026}' => b'.',
            '\0'..='\u{1F}' => b' ',
            c if (c as u32) < 0x100 => c as u32 as u8,
            _ => b'?',
        })
        .collect()
}

/// CRC-16/CCITT (polynomial 0x1021, init 0), as used by CD subchannels.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

struct Builder {
    packs: Vec<Pack>,
    counts: [u8; 16],
}

impl Builder {
    fn push(&mut self, pack_type: u8, track: u8, pos: u8, payload: &[u8; 12]) {
        let mut p = [0u8; 18];
        p[0] = pack_type;
        p[1] = track;
        p[2] = self.packs.len() as u8;
        p[3] = pos.min(15); // block 0, single-byte characters
        p[4..16].copy_from_slice(payload);
        self.packs.push(p);
        self.counts[(pack_type & 0x0F) as usize] =
            self.counts[(pack_type & 0x0F) as usize].saturating_add(1);
    }

    /// Strings (album first, then tracks) as one null-separated stream,
    /// cut into 12-byte packs.
    fn strings(&mut self, pack_type: u8, first_track: u8, items: &[Vec<u8>]) {
        // (track number, index within the string) for every stream byte.
        let mut stream: Vec<(u8, u8, usize)> = Vec::new();
        for (i, s) in items.iter().enumerate() {
            let track = if i == 0 { 0 } else { first_track + i as u8 - 1 };
            for (k, &b) in s.iter().chain(std::iter::once(&0u8)).enumerate() {
                stream.push((b, track, k));
            }
        }
        for chunk in stream.chunks(12) {
            let mut payload = [0u8; 12];
            for (dst, (b, _, _)) in payload.iter_mut().zip(chunk) {
                *dst = *b;
            }
            let (_, track, pos) = chunk[0];
            self.push(pack_type, track, pos.min(15) as u8, &payload);
        }
    }

    /// Raw bytes (genre) as packs of one "string" for track 0.
    fn raw(&mut self, pack_type: u8, data: &[u8]) {
        for chunk in data.chunks(12) {
            let mut payload = [0u8; 12];
            payload[..chunk.len()].copy_from_slice(chunk);
            self.push(pack_type, 0, 0, &payload);
        }
    }
}

/// Error when the text does not fit into one CD-Text block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooMuchText {
    pub packs: usize,
}

/// Encodes `info` into CD-Text packs (with CRC), including the three
/// size-information packs. Returns an empty list if there is no text at all.
pub fn encode(info: &CdTextInfo) -> Result<Vec<Pack>, TooMuchText> {
    let n = info.tracks.len();
    let first = info.first_track.max(1);
    let mut b = Builder {
        packs: Vec::new(),
        counts: [0; 16],
    };

    for pack_type in [TITLE, PERFORMER, SONGWRITER, COMPOSER, ARRANGER, MESSAGE] {
        let mut items = vec![latin1(info.album.get(pack_type).trim())];
        items.extend(info.tracks.iter().map(|t| latin1(t.get(pack_type).trim())));
        if items.iter().all(Vec::is_empty) {
            continue;
        }
        b.strings(pack_type, first, &items);
    }
    if !info.disc_id.trim().is_empty() {
        b.strings(DISC_ID, first, &[latin1(info.disc_id.trim())]);
    }
    if let Some((code, text)) = &info.genre {
        if *code > 0 {
            let mut data = code.to_be_bytes().to_vec();
            data.extend(latin1(text.trim()));
            data.push(0);
            b.raw(GENRE, &data);
        }
    }
    let has_isrc = info.isrc.iter().any(|s| !s.trim().is_empty());
    if !info.upc_ean.trim().is_empty() || has_isrc {
        let mut items = vec![info.upc_ean.trim().as_bytes().to_vec()];
        items.extend((0..n).map(|i| {
            info.isrc
                .get(i)
                .map(|s| s.trim().as_bytes().to_vec())
                .unwrap_or_default()
        }));
        b.strings(UPC_ISRC, first, &items);
    }
    if b.packs.is_empty() {
        return Ok(Vec::new());
    }
    let total = b.packs.len() + 3;
    if total > MAX_PACKS {
        return Err(TooMuchText { packs: total });
    }

    // Size information: 36 bytes in three packs.
    b.counts[(SIZE_INFO & 0x0F) as usize] = 3;
    let mut size = [0u8; 36];
    size[0] = 0x00; // ISO 8859-1
    size[1] = first;
    size[2] = first + n.max(1) as u8 - 1;
    size[3] = 0x00; // no copy protection of the text
    size[4..20].copy_from_slice(&b.counts);
    size[20] = (total - 1) as u8; // last sequence number of block 0
    size[28] = LANGUAGE_ENGLISH;
    for i in 0..3 {
        let mut payload = [0u8; 12];
        payload.copy_from_slice(&size[i * 12..i * 12 + 12]);
        // The "track" byte of the size packs is their index (0, 1, 2).
        b.push(SIZE_INFO, i as u8, 0, &payload);
    }
    // push() counted the size packs again – the table above is authoritative.

    for p in &mut b.packs {
        let crc = !crc16(&p[..16]);
        p[16..18].copy_from_slice(&crc.to_be_bytes());
    }
    Ok(b.packs)
}

/// Binary CD-Text file (`.cdt`) as read by cdrecord / ImgBurn
/// (`CDTEXTFILE` in a cue sheet): 4-byte header + packs + terminating 0.
pub fn to_cdt_file(packs: &[Pack]) -> Vec<u8> {
    let len = (packs.len() * 18 + 2) as u16;
    let mut out = Vec::with_capacity(packs.len() * 18 + 5);
    out.extend(len.to_be_bytes());
    out.extend([0, 0]);
    for p in packs {
        out.extend(p);
    }
    out.push(0);
    out
}

/// The 96 six-bit R-W symbols of one lead-in sector: 4 packs (72 bytes),
/// taken cyclically from `packs` starting at pack `first`.
pub fn rw_symbols(packs: &[Pack], first: usize) -> [u8; 96] {
    let mut bytes = [0u8; 72];
    for k in 0..4 {
        let p = &packs[(first + k) % packs.len()];
        bytes[k * 18..k * 18 + 18].copy_from_slice(p);
    }
    let mut out = [0u8; 96];
    for (g, three) in bytes.chunks(3).enumerate() {
        let v = (three[0] as u32) << 16 | (three[1] as u32) << 8 | three[2] as u32;
        out[g * 4] = (v >> 18) as u8 & 0x3F;
        out[g * 4 + 1] = (v >> 12) as u8 & 0x3F;
        out[g * 4 + 2] = (v >> 6) as u8 & 0x3F;
        out[g * 4 + 3] = v as u8 & 0x3F;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album() -> CdTextInfo {
        CdTextInfo {
            album: TextFields {
                title: "Summer Mix".into(),
                performer: "Various".into(),
                ..Default::default()
            },
            tracks: vec![
                TextFields {
                    title: "Intro".into(),
                    performer: "DJ Ä".into(),
                    ..Default::default()
                },
                TextFields {
                    title: "A rather long song title".into(),
                    performer: "Band".into(),
                    ..Default::default()
                },
            ],
            genre: Some((20, String::new())),
            isrc: vec!["CHA012500001".into(), String::new()],
            first_track: 1,
            ..Default::default()
        }
    }

    #[test]
    fn crc_matches_ccitt_xmodem() {
        assert_eq!(crc16(b"123456789"), 0x31C3);
    }

    #[test]
    fn title_packs_carry_track_and_position() {
        let packs = encode(&album()).unwrap();
        let titles: Vec<&Pack> = packs.iter().filter(|p| p[0] == TITLE).collect();
        // "Summer Mix\0Intro\0A rather long song title\0" = 11 + 6 + 25 = 42 → 4 packs
        assert_eq!(titles.len(), 4);
        assert_eq!(&titles[0][4..16], b"Summer Mix\0I");
        assert_eq!((titles[0][1], titles[0][3]), (0, 0));
        // pack 2 starts inside "Intro" (track 1, 1 char before) …
        assert_eq!(&titles[1][4..16], b"ntro\0A rathe");
        assert_eq!((titles[1][1], titles[1][3]), (1, 1));
        // … pack 3 inside track 2's title, 7 chars in.
        assert_eq!((titles[2][1], titles[2][3]), (2, 7));
        // sequence numbers run through all packs
        for (i, p) in packs.iter().enumerate() {
            assert_eq!(p[2] as usize, i);
        }
    }

    #[test]
    fn latin1_umlauts_and_crc_are_written() {
        let packs = encode(&album()).unwrap();
        let perf: Vec<u8> = packs
            .iter()
            .filter(|p| p[0] == PERFORMER)
            .flat_map(|p| p[4..16].to_vec())
            .collect();
        assert!(perf.starts_with(b"Various\0DJ \xC4\0Band\0"));
        for p in &packs {
            assert_eq!(u16::from_be_bytes([p[16], p[17]]), !crc16(&p[..16]));
        }
    }

    #[test]
    fn size_info_counts_packs() {
        let packs = encode(&album()).unwrap();
        let size: Vec<u8> = packs
            .iter()
            .filter(|p| p[0] == SIZE_INFO)
            .flat_map(|p| p[4..16].to_vec())
            .collect();
        assert_eq!(size.len(), 36);
        assert_eq!((size[1], size[2]), (1, 2));
        let titles = packs.iter().filter(|p| p[0] == TITLE).count() as u8;
        assert_eq!(size[4], titles);
        assert_eq!(size[4 + 7], 1); // one genre pack
        assert_eq!(size[4 + 15], 3); // three size packs
        assert_eq!(size[20] as usize, packs.len() - 1);
        assert_eq!(size[28], LANGUAGE_ENGLISH);
        let sum: usize = size[4..20].iter().map(|&c| c as usize).sum();
        assert_eq!(sum, packs.len());
    }

    #[test]
    fn unused_fields_produce_no_packs() {
        let packs = encode(&album()).unwrap();
        assert!(!packs.iter().any(|p| p[0] == COMPOSER || p[0] == MESSAGE));
        assert!(encode(&CdTextInfo::default()).unwrap().is_empty());
    }

    #[test]
    fn too_much_text_is_rejected() {
        let mut info = album();
        info.tracks = (0..99)
            .map(|i| TextFields {
                title: format!("{i} {}", "x".repeat(40)),
                ..Default::default()
            })
            .collect();
        assert!(encode(&info).is_err());
    }

    #[test]
    fn rw_symbols_are_six_bit_packs() {
        let packs = encode(&album()).unwrap();
        let s = rw_symbols(&packs, 0);
        assert!(s.iter().all(|&v| v < 64));
        // first symbol = top 6 bits of pack type 0x80
        assert_eq!(s[0], 0x80 >> 2);
        // reassemble the first pack
        let mut bits: Vec<u8> = Vec::new();
        for g in s.chunks(4).take(6) {
            let v = (g[0] as u32) << 18 | (g[1] as u32) << 12 | (g[2] as u32) << 6 | g[3] as u32;
            bits.extend([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
        assert_eq!(&bits[..18], &packs[0]);
    }

    #[test]
    fn genre_lookup() {
        assert_eq!(genre_code("Rock"), 23);
        assert_eq!(genre_code("jazz"), 14);
        assert_eq!(genre_code("Synthwave"), 1);
        assert_eq!(genre_code(""), 0);
    }
}
