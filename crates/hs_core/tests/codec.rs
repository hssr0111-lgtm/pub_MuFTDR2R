//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（試験）
//	ファイル名	:	codec.rs
//	目的		:	NIFSQ8圧縮と復号の試験。往復で元に戻ることと、壊れたデータで止まることを確かめる
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use hs_core::codec::{self, BitReader, BitWriter, Decoded, State};

// 小さい書込バッファーで圧縮する。戻値は語の列
fn encode(words: &[u16], channels: usize, room: usize) -> Vec<u16> {
	let mut states = vec![State::NEW; channels];
	let (mut io, mut pos, mut free, mut all) = (vec![0u16; room], 0, 16, vec![]);
	for (step, row) in words.chunks(channels).enumerate() {
		let mut first = 0;
		loop {
			let mut writer = BitWriter { io: &mut io, pos, free };
			let done = codec::encode_step(&mut writer, &mut states, step as i64, &mut first, row);
			(pos, free) = (writer.pos, writer.free);
			if done {
				break;
			}
			// 書きかけの語を残して書き出す
			let last = io[pos];
			all.extend_from_slice(&io[..pos]);
			io.fill(0);
			(io[0], pos) = (last, 0);
		}
	}
	all.extend_from_slice(&io[..=pos]);
	all
}

// 小さい読込バッファーで、steps ステップまで復号する
fn decode(bytes: &[u8], channels: usize, steps: usize, room: usize, swap: bool) -> (Vec<u16>, Decoded) {
	let mut states = vec![State::NEW; channels];
	let (mut top, mut end, mut eof, mut buf, mut count) = (0, 0, false, 0, 0);
	let (mut all, mut row) = (vec![], vec![0; channels]);
	for step in 0..steps {
		let mut first = 0;
		loop {
			let mut reader = BitReader {
				src: &bytes[top..end],
				pos: 0,
				swap,
				eof,
				buf,
				count,
			};
			let result = codec::decode_step(&mut reader, &mut states, step as i64, &mut first, &mut row);
			top += reader.pos;
			(buf, count) = (reader.buf, reader.count);
			assert!(count < 16);
			match result {
				Decoded::Step => break,
				Decoded::More => {
					let next = bytes.len().min(top + room);
					eof = next == end && next == bytes.len();
					end = next;
				}
				_ => return (all, result),
			}
		}
		all.extend_from_slice(&row);
	}
	(all, Decoded::Step)
}

// 差分の大きさが途中で変わる語の列。端の値と、変わらないチャンネルも入れる
fn sample(channels: usize, steps: usize) -> Vec<u16> {
	let mut x = 88172645463325252u64;
	let mut words = vec![0u16; channels * steps];
	for i in channels..words.len() {
		x ^= x << 13;
		x ^= x >> 7;
		x ^= x << 17;
		let (ch, step) = (i % channels, i / channels);
		let before = words[i - channels];
		let bits = (step / 50 + ch) % 17;
		words[i] = match x >> 58 {
			_ if ch == 1 => 1234,
			0 => before.wrapping_add(0x8000),
			1 => before.wrapping_add(0x7FFF),
			2 => before.wrapping_add(0x8001),
			_ => before
				.wrapping_add((x & ((1 << bits) - 1)) as u16)
				.wrapping_sub((1u32 << bits >> 1) as u16),
		};
	}
	words
}

#[test]
fn round_trip() {
	for channels in [1, 3, 20] {
		let words = sample(channels, 900);
		let packed = encode(&words, channels, 5);
		// 書込バッファーの大きさで、結果は変わらない
		assert_eq!(packed, encode(&words, channels, 100_000));
		let little: Vec<u8> = packed.iter().flat_map(|w| w.to_le_bytes()).collect();
		let big: Vec<u8> = packed.iter().flat_map(|w| w.to_be_bytes()).collect();
		for room in [16, 17, 100_000] {
			assert_eq!(
				decode(&little, channels, 900, room, false),
				(words.clone(), Decoded::Step)
			);
			assert_eq!(decode(&big, channels, 900, room, true), (words.clone(), Decoded::Step));
		}
	}
}

// 途中で切れたデータは、そこまでを復号して止まる
#[test]
fn truncated() {
	let words = sample(3, 300);
	let bytes: Vec<u8> = encode(&words, 3, 64).iter().flat_map(|w| w.to_le_bytes()).collect();
	for len in 0..bytes.len() - 4 {
		let (part, result) = decode(&bytes[..len], 3, 300, 32, false);
		assert_eq!(result, Decoded::Exhausted, "len {len}");
		assert!(words.starts_with(&part));
	}
}

// 値が変わらなければ、1語を1bitで書く
#[test]
fn constant_is_short() {
	assert!(encode(&vec![7; 16_000], 1, 4096).len() < 1010);
}
