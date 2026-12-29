//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	codec.rs
//	目的		:	NIFSQ8圧縮の C ABI。引数の説明は include/HsRust.h
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};

use hs_core::codec::{self, BitReader, BitWriter, Decoded, State};

use crate::{guard, to_slice, to_slice_mut};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	復号の読込バッファーとビットバッファー
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
pub struct HsrBitReader {
	pub io: *const u8, // 読込バッファー
	pub io_size: i64,  // 読込バッファー内の有効な大きさ [byte]
	pub io_pos: i64,   // 読込バッファー内の次の位置 [byte]
	pub buf: u32,      // ビットバッファー
	pub count: i32,    // ビットバッファー内の未使用の bit 数
	pub swap: i32,     // 0以外:語の上下の byte を入れ替える
	pub eof: i32,      // 0以外:この後のデータはない
}

// 並びが C++ 側と同じであることを、コンパイル時に確かめる
const _: () = {
	assert!(size_of::<HsrBitReader>() == 40 && offset_of!(HsrBitReader, swap) == 32);
	assert!(size_of::<State>() == 116 && offset_of!(State, history) == 12 && offset_of!(State, tree) == 114);
};

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_nifsq8_decode
// [機能]	1ステップを復号する
// [引数]	HsRust.h を参照
// [戻値]	0:1ステップ、1:終端符号、2:データ不足、3:形式の誤り、4:読み足しが要る、-1:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// reader と first は null か有効な領域で、reader.io は io_size byte 読めること。
/// state と out は words 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_nifsq8_decode(
	reader: *mut HsrBitReader,
	state: *mut State,
	words: i64,
	step: i64,
	first: *mut i64,
	out: *mut u16,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (reader, next) = unsafe { (reader.as_mut()?, first.as_mut()?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let src = unsafe { to_slice(reader.io, reader.io_size)? };
		// SAFETY: 呼ぶ側の条件と同じ
		let (state, out) = unsafe { (to_slice_mut(state, words)?, to_slice_mut(out, words)?) };
		let mut bits = BitReader {
			src,
			pos: usize::try_from(reader.io_pos).ok()?,
			swap: reader.swap != 0,
			eof: reader.eof != 0,
			buf: u64::from(reader.buf) << 32,
			count: u32::try_from(reader.count).ok().filter(|&n| n < 16)?,
		};
		let mut first = usize::try_from(*next).ok()?;
		let result = codec::decode_step(&mut bits, state, step, &mut first, out);
		reader.io_pos = bits.pos as i64;
		reader.buf = (bits.buf >> 32) as u32;
		reader.count = bits.count as i32;
		*next = first as i64;
		Some(match result {
			Decoded::Step => 0,
			Decoded::End => 1,
			Decoded::Exhausted => 2,
			Decoded::FormatError => 3,
			Decoded::More => 4,
		})
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_nifsq8_encode
// [機能]	1ステップを圧縮する
// [引数]	HsRust.h を参照
// [戻値]	1:終わり、2:書込バッファーの書き出しが要る、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// io_pos、bit_free、first は null か1個の領域。io は io_len 個、state は words 個の初期化済みの領域で、ほかと重ならないこと。
/// word は words 個読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_nifsq8_encode(
	io: *mut u16,
	io_len: i64,
	io_pos: *mut i64,
	bit_free: *mut i32,
	state: *mut State,
	word: *const u16,
	words: i64,
	step: i64,
	first: *mut i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (io_pos, bit_free, next) = unsafe { (io_pos.as_mut()?, bit_free.as_mut()?, first.as_mut()?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (io, state) = unsafe { (to_slice_mut(io, io_len)?, to_slice_mut(state, words)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let word = unsafe { to_slice(word, words)? };
		let mut bits = BitWriter {
			io,
			pos: usize::try_from(*io_pos).ok().filter(|&n| (n as i64) < io_len)?,
			free: u32::try_from(*bit_free).ok().filter(|n| (1..=16).contains(n))?,
		};
		let mut first = usize::try_from(*next).ok()?;
		let done = codec::encode_step(&mut bits, state, step, &mut first, word);
		*io_pos = bits.pos as i64;
		*bit_free = bits.free as i32;
		*next = first as i64;
		Some(if done { 1 } else { 2 })
	})
	.unwrap_or(0)
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::ptr::{null, null_mut};

	// null は、何もせずに失敗を返す
	#[test]
	fn arguments() {
		// SAFETY: null だけを渡す
		unsafe {
			assert_eq!(
				hsr_nifsq8_decode(null_mut(), null_mut(), 1, 0, null_mut(), null_mut()),
				-1
			);
			let (n, p) = (null_mut(), null_mut());
			assert_eq!(
				hsr_nifsq8_encode(null_mut(), 0, n, null_mut(), null_mut(), null(), 0, 0, p),
				0
			);
		}
	}
}
