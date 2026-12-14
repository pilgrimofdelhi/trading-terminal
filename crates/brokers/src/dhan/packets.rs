//! Dhan's live feed binary packets: decoding every response code, and the JSON
//! subscribe messages. docs/brokers/dhan-api.md §5.
//!
//! Every packet is little-endian and packed, behind an 8-byte header: response
//! code (u8), message length (u16), exchange segment (u8), security id (u32).
//! Unverified against the live feed (the token rides in the URL, so it could
//! not be tried through the proxy):
//! - whether the length counts the header. Packets of a known code are sized
//!   from the fixed table instead; the length only sizes unknown ones, read the
//!   way the frame's known packets showed it to be meant.
//! - whether a frame carries one packet (the SDK assumes so) or several
//!   stacked (the depth docs say so). [`decode_frame`] reads any number.
//! - the index packet (code 1) has no documented layout: read as a ticker
//!   when it is ticker-sized.

use serde::Serialize;

/// The header every packet starts with.
pub const HEADER: usize = 8;

/// Exchange segments: the feed's number for each and the API's name.
pub const SEGMENTS: [(u8, &str); 8] =
    [(0, "IDX_I"), (1, "NSE_EQ"), (2, "NSE_FNO"), (3, "NSE_CURRENCY"), (4, "BSE_EQ"), (5, "MCX_COMM"), (7, "BSE_CURRENCY"), (8, "BSE_FNO")];

/// The API's name of a feed segment number.
pub fn segment_name(code: u8) -> Option<&'static str> {
    SEGMENTS.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// The feed's number of an API segment name.
pub fn segment_code(name: &str) -> Option<u8> {
    SEGMENTS.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
}

/// Response codes.
pub mod code {
    pub const INDEX: u8 = 1;
    pub const TICKER: u8 = 2;
    pub const DEPTH: u8 = 3;
    pub const QUOTE: u8 = 4;
    pub const OI: u8 = 5;
    pub const PREV_CLOSE: u8 = 6;
    pub const MARKET_STATUS: u8 = 7;
    pub const FULL: u8 = 8;
    pub const DISCONNECT: u8 = 50;
}

/// A packet's whole size, header included, by its code; `None` where the
/// docs give none (index, market status).
pub fn fixed_size(c: u8) -> Option<usize> {
    Some(match c {
        code::TICKER | code::PREV_CLOSE => 16,
        code::DEPTH => 112,
        code::QUOTE => 50,
        code::OI => 12,
        code::FULL => 162,
        code::DISCONNECT => 10,
        _ => return None,
    })
}

/// Who a packet is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    pub code: u8,
    /// As sent; see the module's note on what it counts.
    pub len: u16,
    pub segment: u8,
    pub security_id: u32,
}

/// Quote (4), and the same fields of Full (8).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quote {
    pub ltp: f32,
    pub ltq: u16,
    /// Last trade time, epoch seconds as sent (see [`crate::dhan::feed`] on its base).
    pub ltt: u32,
    pub atp: f32,
    pub volume: u32,
    pub total_sell_qty: u32,
    pub total_buy_qty: u32,
    pub open: f32,
    /// Only after the close.
    pub close: f32,
    pub high: f32,
    pub low: f32,
}

/// One level of the 5-level book in Full (8) and the legacy depth packet (3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Level {
    pub bid_qty: u32,
    pub ask_qty: u32,
    pub bid_orders: u16,
    pub ask_orders: u16,
    pub bid: f32,
    pub ask: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Full {
    pub quote: Quote,
    pub oi: u32,
    pub oi_high: u32,
    pub oi_low: u32,
    pub depth: [Level; 5],
}

/// What a packet says.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// Ticker (2), and an index packet (1) of the same size.
    Ticker { ltp: f32, ltt: u32 },
    Quote(Quote),
    Oi { oi: u32 },
    PrevClose { close: f32, oi: u32 },
    /// The docs give no payload: the bytes after the header, as sent.
    MarketStatus { raw: Vec<u8> },
    Full(Box<Full>),
    /// Legacy depth (3).
    Depth { ltp: f32, depth: [Level; 5] },
    /// The server is closing the connection, with Dhan's reason (807 token
    /// expired, 808 auth failed, 809 token invalid, 805 too many connections…).
    Disconnect { reason: u16 },
    /// A code this decoder does not know, or an index packet of another size.
    Unknown { raw: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub header: Header,
    pub body: Body,
}

/// Reading a frame stopped early: what was read, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub packets: Vec<Packet>,
    /// Bytes left unread at the end: a truncated packet, or an unknown one
    /// that could not be sized. 0 when the whole frame was read.
    pub unread: usize,
}

struct Reader<'a> {
    b: &'a [u8],
}

impl Reader<'_> {
    fn u8(&self, at: usize) -> u8 {
        self.b[at]
    }
    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.b[at], self.b[at + 1]])
    }
    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.b[at..at + 4].try_into().unwrap_or_default())
    }
    fn f32(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.b[at..at + 4].try_into().unwrap_or_default())
    }
}

fn read_header(b: &[u8]) -> Header {
    let r = Reader { b };
    Header { code: r.u8(0), len: r.u16(1), segment: r.u8(3), security_id: r.u32(4) }
}

fn read_quote(r: &Reader<'_>) -> Quote {
    Quote {
        ltp: r.f32(8),
        ltq: r.u16(12),
        ltt: r.u32(14),
        atp: r.f32(18),
        volume: r.u32(22),
        total_sell_qty: r.u32(26),
        total_buy_qty: r.u32(30),
        open: r.f32(34),
        close: r.f32(38),
        high: r.f32(42),
        low: r.f32(46),
    }
}

fn levels(r: &Reader<'_>, from: usize) -> [Level; 5] {
    std::array::from_fn(|i| {
        let at = from + i * 20;
        Level { bid_qty: r.u32(at), ask_qty: r.u32(at + 4), bid_orders: r.u16(at + 8), ask_orders: r.u16(at + 10), bid: r.f32(at + 12), ask: r.f32(at + 16) }
    })
}

/// One packet of exactly its size (header included).
fn body(b: &[u8]) -> Body {
    let r = Reader { b };
    match (b[0], b.len()) {
        (code::TICKER | code::INDEX, 16) => Body::Ticker { ltp: r.f32(8), ltt: r.u32(12) },
        (code::QUOTE, 50) => Body::Quote(read_quote(&r)),
        (code::OI, 12) => Body::Oi { oi: r.u32(8) },
        (code::PREV_CLOSE, 16) => Body::PrevClose { close: r.f32(8), oi: r.u32(12) },
        (code::MARKET_STATUS, _) => Body::MarketStatus { raw: b[HEADER..].to_vec() },
        (code::DEPTH, 112) => Body::Depth { ltp: r.f32(8), depth: levels(&r, 12) },
        (code::FULL, 162) => {
            let q = Quote {
                ltp: r.f32(8),
                ltq: r.u16(12),
                ltt: r.u32(14),
                atp: r.f32(18),
                volume: r.u32(22),
                total_sell_qty: r.u32(26),
                total_buy_qty: r.u32(30),
                open: r.f32(46),
                close: r.f32(50),
                high: r.f32(54),
                low: r.f32(58),
            };
            Body::Full(Box::new(Full { quote: q, oi: r.u32(34), oi_high: r.u32(38), oi_low: r.u32(42), depth: levels(&r, 62) }))
        }
        (code::DISCONNECT, 10) => Body::Disconnect { reason: r.u16(8) },
        _ => Body::Unknown { raw: b[HEADER.min(b.len())..].to_vec() },
    }
}

/// Every packet in one binary frame, stacked or alone.
///
/// A known code takes its fixed size. An unknown one (index, market status, a
/// new code) is sized by its length field, read as the frame's known packets
/// showed it to be meant (whole packet or payload only; whole when the frame
/// has nothing to tell by). Reading stops at a packet that does not fit.
pub fn decode_frame(buf: &[u8]) -> Frame {
    // Does the length field count the header? Ask the known packets.
    let mut includes_header: Option<bool> = None;
    let mut off = 0;
    while off + HEADER <= buf.len() {
        let h = read_header(&buf[off..]);
        match fixed_size(h.code) {
            Some(size) if h.len as usize == size => {
                includes_header = Some(true);
                break;
            }
            Some(size) if h.len as usize + HEADER == size => {
                includes_header = Some(false);
                break;
            }
            Some(size) => off += size,
            None => break,
        }
    }
    let includes_header = includes_header.unwrap_or(true);

    let mut packets = Vec::new();
    let mut off = 0;
    while off + HEADER <= buf.len() {
        let rest = &buf[off..];
        let h = read_header(rest);
        let size = match fixed_size(h.code) {
            Some(size) => size,
            None => {
                let len = h.len as usize;
                let by_len = if includes_header { len } else { len + HEADER };
                match h.code {
                    // Ticker-like whichever way the length is meant.
                    code::INDEX if len == 16 || len == 8 => 16,
                    code::MARKET_STATUS if (includes_header && len <= HEADER) || len == 0 => HEADER,
                    _ if by_len >= HEADER && by_len <= rest.len() => by_len,
                    // A lone packet with a length that fits neither way: the rest of the frame.
                    code::INDEX | code::MARKET_STATUS if packets.is_empty() => rest.len(),
                    _ => break,
                }
            }
        };
        if size > rest.len() {
            break;
        }
        packets.push(Packet { header: h, body: body(&rest[..size]) });
        off += size;
    }
    Frame { packets, unread: buf.len() - off }
}

/// What a subscription asks for. Unsubscribing is the same code plus one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// LTP and its time: 16-byte packets.
    Ticker,
    /// LTP, LTQ, LTT, ATP, volume and the day's OHLC: what bars are built from.
    Quote,
    /// Quote with OI and 5 levels of depth.
    Full,
}

impl Mode {
    pub fn subscribe_code(self) -> u8 {
        match self {
            Mode::Ticker => 15,
            Mode::Quote => 17,
            Mode::Full => 21,
        }
    }

    pub fn unsubscribe_code(self) -> u8 {
        self.subscribe_code() + 1
    }
}

/// `{"RequestCode":12}`: closes the feed (the SDK's code; one doc page says 11).
pub const DISCONNECT_REQUEST: &str = r#"{"RequestCode":12}"#;

/// Instruments one subscribe message may carry.
pub const MAX_PER_MESSAGE: usize = 100;

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Request<'a> {
    request_code: u8,
    instrument_count: usize,
    instrument_list: Vec<Item<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Item<'a> {
    exchange_segment: &'a str,
    security_id: &'a str,
}

/// The JSON messages that (un)subscribe `items` (segment name, security id),
/// at most [`MAX_PER_MESSAGE`] each.
pub fn requests<S: AsRef<str>>(request_code: u8, items: &[(S, S)]) -> Vec<String> {
    items
        .chunks(MAX_PER_MESSAGE)
        .map(|chunk| {
            let instrument_list: Vec<Item<'_>> = chunk.iter().map(|(seg, id)| Item { exchange_segment: seg.as_ref(), security_id: id.as_ref() }).collect();
            serde_json::to_string(&Request { request_code, instrument_count: instrument_list.len(), instrument_list }).unwrap_or_default()
        })
        .collect()
}

/// Test and fixture helpers: packets as the feed would send them.
pub mod encode {
    use super::*;

    /// A header; `len` is the whole packet's size.
    pub fn header(code: u8, len: usize, segment: u8, security_id: u32) -> Vec<u8> {
        let mut b = vec![code];
        b.extend_from_slice(&(len as u16).to_le_bytes());
        b.push(segment);
        b.extend_from_slice(&security_id.to_le_bytes());
        b
    }

    pub fn ticker(segment: u8, id: u32, ltp: f32, ltt: u32) -> Vec<u8> {
        let mut b = header(code::TICKER, 16, segment, id);
        b.extend_from_slice(&ltp.to_le_bytes());
        b.extend_from_slice(&ltt.to_le_bytes());
        b
    }

    pub fn prev_close(segment: u8, id: u32, close: f32) -> Vec<u8> {
        let mut b = header(code::PREV_CLOSE, 16, segment, id);
        b.extend_from_slice(&close.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    pub fn oi(segment: u8, id: u32, oi: u32) -> Vec<u8> {
        let mut b = header(code::OI, 12, segment, id);
        b.extend_from_slice(&oi.to_le_bytes());
        b
    }

    pub fn quote(segment: u8, id: u32, q: &Quote) -> Vec<u8> {
        let mut b = header(code::QUOTE, 50, segment, id);
        b.extend_from_slice(&q.ltp.to_le_bytes());
        b.extend_from_slice(&q.ltq.to_le_bytes());
        b.extend_from_slice(&q.ltt.to_le_bytes());
        b.extend_from_slice(&q.atp.to_le_bytes());
        for v in [q.volume, q.total_sell_qty, q.total_buy_qty] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [q.open, q.close, q.high, q.low] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b
    }

    pub fn full(segment: u8, id: u32, f: &Full) -> Vec<u8> {
        let q = &f.quote;
        let mut b = header(code::FULL, 162, segment, id);
        b.extend_from_slice(&q.ltp.to_le_bytes());
        b.extend_from_slice(&q.ltq.to_le_bytes());
        b.extend_from_slice(&q.ltt.to_le_bytes());
        b.extend_from_slice(&q.atp.to_le_bytes());
        for v in [q.volume, q.total_sell_qty, q.total_buy_qty, f.oi, f.oi_high, f.oi_low] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [q.open, q.close, q.high, q.low] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for l in &f.depth {
            b.extend_from_slice(&l.bid_qty.to_le_bytes());
            b.extend_from_slice(&l.ask_qty.to_le_bytes());
            b.extend_from_slice(&l.bid_orders.to_le_bytes());
            b.extend_from_slice(&l.ask_orders.to_le_bytes());
            b.extend_from_slice(&l.bid.to_le_bytes());
            b.extend_from_slice(&l.ask.to_le_bytes());
        }
        b
    }

    pub fn disconnect(reason: u16) -> Vec<u8> {
        let mut b = header(code::DISCONNECT, 10, 0, 0);
        b.extend_from_slice(&reason.to_le_bytes());
        b
    }
}

#[cfg(test)]
mod tests {
    use super::encode::*;
    use super::*;

    fn reliance_quote() -> Quote {
        Quote {
            ltp: 1283.7,
            ltq: 25,
            ltt: 1_797_241_799,
            atp: 1284.12,
            volume: 9_876_543,
            total_sell_qty: 120_000,
            total_buy_qty: 80_000,
            open: 1285.5,
            close: 0.0,
            high: 1294.1,
            low: 1276.8,
        }
    }

    #[test]
    fn sizes_and_segments() {
        assert_eq!(ticker(1, 2885, 1.0, 0).len(), 16);
        assert_eq!(quote(1, 2885, &reliance_quote()).len(), 50);
        assert_eq!(full(1, 2885, &Full::default()).len(), 162);
        assert_eq!(oi(2, 1, 5).len(), 12);
        assert_eq!(disconnect(807).len(), 10);
        assert_eq!(segment_name(4), Some("BSE_EQ"));
        assert_eq!(segment_name(6), None);
        assert_eq!(segment_code("IDX_I"), Some(0));
    }

    #[test]
    fn a_quote_reads_back() {
        let f = decode_frame(&quote(1, 2885, &reliance_quote()));
        assert_eq!(f.unread, 0);
        assert_eq!(f.packets.len(), 1);
        let p = &f.packets[0];
        assert_eq!(p.header, Header { code: 4, len: 50, segment: 1, security_id: 2885 });
        assert_eq!(p.body, Body::Quote(reliance_quote()));
    }

    #[test]
    fn a_full_packet_reads_its_depth() {
        let mut full_p = Full { quote: reliance_quote(), oi: 7, oi_high: 9, oi_low: 3, ..Default::default() };
        full_p.depth[0] = Level { bid_qty: 100, ask_qty: 50, bid_orders: 3, ask_orders: 2, bid: 1283.6, ask: 1283.7 };
        full_p.depth[4] = Level { bid_qty: 1, ask_qty: 2, bid_orders: 1, ask_orders: 1, bid: 1283.2, ask: 1284.1 };
        let f = decode_frame(&full(2, 35001, &full_p));
        assert_eq!(f.packets[0].body, Body::Full(Box::new(full_p)));
    }

    #[test]
    fn stacked_packets_are_all_read() {
        let mut frame = prev_close(1, 2885, 1280.0);
        frame.extend(quote(1, 2885, &reliance_quote()));
        frame.extend(ticker(0, 13, 25931.5, 1_797_241_800));
        frame.extend(oi(2, 35001, 1234));
        let f = decode_frame(&frame);
        assert_eq!(f.unread, 0);
        let codes: Vec<u8> = f.packets.iter().map(|p| p.header.code).collect();
        assert_eq!(codes, vec![6, 4, 2, 5]);
        assert_eq!(f.packets[0].body, Body::PrevClose { close: 1280.0, oi: 0 });
        assert_eq!(f.packets[2].body, Body::Ticker { ltp: 25931.5, ltt: 1_797_241_800 });
        assert_eq!(f.packets[3].body, Body::Oi { oi: 1234 });
    }

    #[test]
    fn a_length_without_the_header_is_read_too() {
        // Lengths counting the payload only: known packets still read by their size,
        // and an index packet of unknown layout is sized the same way.
        let mut a = ticker(1, 2885, 10.0, 1);
        a[1..3].copy_from_slice(&8u16.to_le_bytes());
        let mut idx = header(code::INDEX, 8, 0, 13);
        idx.extend_from_slice(&25000.5f32.to_le_bytes());
        idx.extend_from_slice(&5u32.to_le_bytes());
        let mut status = header(code::MARKET_STATUS, 4, 0, 0);
        status.extend_from_slice(&[1, 0, 0, 0]);
        let mut frame = a.clone();
        frame.extend(&idx);
        frame.extend(&status);
        frame.extend(&a);
        let f = decode_frame(&frame);
        assert_eq!(f.unread, 0, "{f:?}");
        assert_eq!(f.packets.len(), 4);
        assert_eq!(f.packets[1].body, Body::Ticker { ltp: 25000.5, ltt: 5 });
        assert_eq!(f.packets[2].body, Body::MarketStatus { raw: vec![1, 0, 0, 0] });
    }

    #[test]
    fn index_and_status_packets() {
        let mut idx = ticker(0, 13, 25931.5, 99);
        idx[0] = code::INDEX;
        assert_eq!(decode_frame(&idx).packets[0].body, Body::Ticker { ltp: 25931.5, ltt: 99 });
        let status = header(code::MARKET_STATUS, 8, 0, 0);
        assert_eq!(decode_frame(&status).packets[0].body, Body::MarketStatus { raw: vec![] });
        // An index packet of a size never seen: kept raw, not mistaken for a ticker.
        let mut odd = header(code::INDEX, 20, 0, 13);
        odd.extend_from_slice(&[0; 12]);
        let f = decode_frame(&odd);
        assert_eq!(f.packets[0].body, Body::Unknown { raw: vec![0; 12] });
    }

    #[test]
    fn disconnect_carries_its_reason() {
        let f = decode_frame(&disconnect(807));
        assert_eq!(f.packets[0].body, Body::Disconnect { reason: 807 });
    }

    #[test]
    fn truncated_input_stops_cleanly() {
        let q = quote(1, 2885, &reliance_quote());
        let mut frame = ticker(1, 1, 1.0, 1);
        frame.extend_from_slice(&q[..30]);
        let f = decode_frame(&frame);
        assert_eq!(f.packets.len(), 1);
        assert_eq!(f.unread, 30);
        assert_eq!(decode_frame(&[2, 16, 0]).unread, 3, "less than a header");
        assert_eq!(decode_frame(&[]), Frame { packets: vec![], unread: 0 });
        // An unknown code with a length past the frame: stop, do not panic.
        let mut junk = header(99, 400, 1, 1);
        junk.extend_from_slice(&[0; 4]);
        assert_eq!(decode_frame(&junk).unread, 12);
    }

    #[test]
    fn subscribe_messages_come_in_hundreds() {
        let items: Vec<(String, String)> = (0..250).map(|i| ("NSE_EQ".to_string(), i.to_string())).collect();
        let msgs = requests(Mode::Quote.subscribe_code(), &items);
        assert_eq!(msgs.len(), 3);
        let first: serde_json::Value = serde_json::from_str(&msgs[0]).unwrap();
        assert_eq!(first["RequestCode"], 17);
        assert_eq!(first["InstrumentCount"], 100);
        assert_eq!(first["InstrumentList"][0], serde_json::json!({ "ExchangeSegment": "NSE_EQ", "SecurityId": "0" }));
        let last: serde_json::Value = serde_json::from_str(&msgs[2]).unwrap();
        assert_eq!(last["InstrumentCount"], 50);
        assert_eq!(Mode::Quote.unsubscribe_code(), 18);
        assert_eq!(Mode::Ticker.subscribe_code(), 15);
        assert_eq!(Mode::Full.unsubscribe_code(), 22);
        assert!(requests::<&str>(15, &[]).is_empty());
    }
}
