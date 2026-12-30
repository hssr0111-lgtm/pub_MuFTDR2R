//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	stat.rs
//	目的		:	統計の C ABI。引数の説明は include/HsRust.h
//	作成		:	2026/12/26	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};

use hs_core::stat::{self, Part, Segment, StatValues};

use crate::{HsrChannel, HsrData, guard, to_channel, to_slice, to_slice_mut, to_view};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	統計に加える表と範囲
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
pub struct HsrStatPart {
	pub data: HsrData, // 表
	pub pos: i64,      // 最初の表示位置
	pub steps: i64,    // ステップ数
}

// 並びが C++ の HsStatSegment、EHsStatKind と同じであることを、コンパイル時に確かめる
const _: () = {
	assert!(size_of::<HsrStatPart>() == 112 && offset_of!(HsrStatPart, pos) == 96);
	assert!(size_of::<Segment>() == 16 && offset_of!(Segment, range) == 8);
	assert!(
		size_of::<StatValues>() == 48 && offset_of!(StatValues, stdev) == 24 && offset_of!(StatValues, sum2) == 40
	);
};

// 列挙の結果を配列に入れて、数を返す。入り切らなければ None
fn store<T>(items: impl Iterator<Item = T>, out: &mut [T]) -> Option<i64> {
	let mut count = 0;
	for item in items {
		*out.get_mut(count)? = item;
		count += 1;
	}
	i64::try_from(count).ok()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_from_lines
// [機能]	読み取り線の位置 + offset から range 点の区間を作る
// [引数]	HsRust.h を参照
// [戻値]	作った数。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// pos は null か pos_len 個読め、out は null か pos_len 個の初期化済みの領域で、互いに重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_from_lines(
	limit: i64,
	pos: *const i64,
	pos_len: i64,
	offset: i32,
	range: i32,
	out: *mut Segment,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (pos, out) = unsafe { (to_slice(pos, pos_len)?, to_slice_mut(out, pos_len)?) };
		store(stat::from_lines(limit, pos, offset, range), out)
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_between_lines
// [機能]	読み取り線の間の区間を作る
// [引数]	HsRust.h を参照
// [戻値]	作った数。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// hsr_stat_from_lines と同じ
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_between_lines(
	limit: i64,
	pos: *const i64,
	pos_len: i64,
	alternate: i32,
	out: *mut Segment,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (pos, out) = unsafe { (to_slice(pos, pos_len)?, to_slice_mut(out, pos_len)?) };
		store(stat::between_lines(limit, pos, alternate != 0), out)
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_multi
// [機能]	読み取り線ごとに、全区分の区間を作る
// [引数]	HsRust.h を参照
// [戻値]	作った数。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// pos は pos_len 個、delay と range は parts 個読め、out は pos_len * parts 個の初期化済みの領域で、
/// 互いに重ならないこと。どれも null は可
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_multi(
	limit: i64,
	pos: *const i64,
	pos_len: i64,
	base: i32,
	delay: *const i32,
	range: *const i32,
	parts: i64,
	out: *mut Segment,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (pos, delay, range) = unsafe {
			(
				to_slice(pos, pos_len)?,
				to_slice(delay, parts)?,
				to_slice(range, parts)?,
			)
		};
		// SAFETY: 呼ぶ側の条件と同じ
		let out = unsafe { to_slice_mut(out, pos_len.checked_mul(parts)?)? };
		store(
			stat::multi(limit, pos, base, delay.iter().copied().zip(range.iter().copied())),
			out,
		)
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_split
// [機能]	表示範囲を等間隔に区切る開始位置を作る
// [引数]	HsRust.h を参照
// [戻値]	数。引数が不正か、out に入り切らなければ -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// out は null か、out_len 個の初期化済みの領域であること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_split(start: i64, end: i64, range: i64, out: *mut i64, out_len: i64) -> i64 {
	guard(|| {
		let positions = stat::split_positions(start, end, range)?;
		if out.is_null() {
			return i64::try_from(positions.count()).ok();
		}
		// SAFETY: 呼ぶ側の条件と同じ
		store(positions, unsafe { to_slice_mut(out, out_len)? })
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_begin
// [機能]	1区間の条件列を求め、統計の値を初期化する
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// cond は4個、value は channels 個、count は channels 個の初期化済みの領域で、互いに重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_begin(
	start: i64,
	range: i64,
	rate: f64,
	cond: *mut f64,
	value: *mut StatValues,
	count: *mut i64,
	channels: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (value, count) = unsafe { (to_slice_mut(value, channels)?, to_slice_mut(count, channels)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		unsafe { to_slice_mut(cond, 4)? }.copy_from_slice(&stat::conditions(start, range, rate));
		value.fill(StatValues::EMPTY);
		count.fill(0);
		Some(())
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_add
// [機能]	続いたステップの値を統計に加える
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(値は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// part は parts 個、part.data.raw は raw_size byte、channel は channels 個読めること。
/// part_no は null か channels 個読めること。
/// value と count は channels 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_add(
	part: *const HsrStatPart,
	parts: i64,
	channel: *const HsrChannel,
	part_no: *const i32,
	correct: i32,
	value: *mut StatValues,
	count: *mut i64,
	channels: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (part, channel) = unsafe { (to_slice(part, parts)?, to_slice(channel, channels)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let part_no = unsafe { to_slice(part_no, if part_no.is_null() { 0 } else { channels })? };
		// SAFETY: 呼ぶ側の条件と同じ
		let (value, count) = unsafe { (to_slice_mut(value, channels)?, to_slice_mut(count, channels)?) };
		let part = part.iter().map(|p| {
			Some(Part {
				// SAFETY: 呼ぶ側の条件と同じ
				data: unsafe { to_view(&p.data) }?,
				pos: p.pos,
				steps: p.steps,
			})
		});
		let part = part.collect::<Option<Vec<_>>>()?;
		let channel = |i: usize| {
			let no = part_no.get(i).map_or(Ok(0), |&n| usize::try_from(n)).ok()?;
			Some((no, to_channel(channel.get(i)?)?))
		};
		stat::add(&part, channel, correct != 0, value, count).ok()
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_stat_end
// [機能]	合計と点数から、平均と標準偏差を求める
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// value は channels 個の初期化済みの領域、count は channels 個読めて、互いに重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_stat_end(value: *mut StatValues, count: *const i64, channels: i64) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (value, count) = unsafe { (to_slice_mut(value, channels)?, to_slice(count, channels)?) };
		value.iter_mut().zip(count).for_each(|(v, &n)| stat::finish(v, n));
		Some(())
	})
	.is_some()
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::ptr::{null, null_mut};

	// null と長さ 0、入り切らない出力先の扱い
	#[test]
	fn arguments() {
		let pos = [0i64, 10, 20];
		let mut seg = [Segment::default(); 3];
		let mut split = [0i64; 2];
		// SAFETY: null か、この試験の中の有効な領域だけを、正しい長さで渡す
		unsafe {
			assert_eq!(hsr_stat_from_lines(100, pos.as_ptr(), 3, 0, 5, seg.as_mut_ptr()), 3);
			assert_eq!(seg[2], Segment { start: 20, range: 5 });
			assert_eq!(hsr_stat_from_lines(100, null(), 0, 0, 5, null_mut()), 0);
			assert_eq!(hsr_stat_from_lines(100, null(), 3, 0, 5, seg.as_mut_ptr()), -1);
			assert_eq!(hsr_stat_from_lines(100, pos.as_ptr(), -1, 0, 5, seg.as_mut_ptr()), -1);
			assert_eq!(hsr_stat_between_lines(100, pos.as_ptr(), 3, 1, seg.as_mut_ptr()), 1);
			assert_eq!(hsr_stat_split(0, 40, 10, null_mut(), 0), 3);
			assert_eq!(hsr_stat_split(0, 40, 10, split.as_mut_ptr(), 2), -1);
			assert_eq!(hsr_stat_split(0, 40, 0, null_mut(), 0), -1);
			assert_eq!(hsr_stat_add(null(), 1, null(), null(), 1, null_mut(), null_mut(), 0), 0);
			assert_eq!(hsr_stat_begin(0, 1, 1.0, null_mut(), null_mut(), null_mut(), 0), 0);
			assert_eq!(hsr_stat_end(null_mut(), null(), 1), 0);
		}
	}
}
