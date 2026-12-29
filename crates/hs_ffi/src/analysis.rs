//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
//	装置		:	MuFTDR2R 時系列データ表示・解析（C++との境界）
//	ファイル名	:	analysis.rs
//	目的		:	2次元頻度、読み取り線の検索、フィルター、FFT、周波数の変換の C ABI。引数の説明は include/HsRust.h
//	作成		:	2026/12/27	渡辺　裕朗
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
use std::mem::{offset_of, size_of};

use hs_core::autoline::{self, BandState, Condition, CrossState, Lines};
use hs_core::filter::{self, Limit, Pass, Target, Values};
use hs_core::hist::{self, Axis};
use hs_core::{fft, resample};

use crate::{HsrChannel, HsrData, HsrTimeAxis, guard, to_channel, to_slice, to_slice_mut, to_time_axis, to_view};

//---------------------------------------------------------------------------------------------------------------------
//	目的:	2次元頻度の1軸
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HsrAxis {
	pub data: HsrData,       // チャンネルの表
	pub rows: HsrTimeAxis,   // 数える番号が、ほかの表の行の番号のとき、その表の時間軸
	pub channel: HsrChannel, // 数えるチャンネル
	pub from: f64,           // 範囲の下限
	pub to: f64,             // 範囲の上限
	pub tick: f64,           // 区分の幅
	pub bins: i32,           // 区分の数
	pub reserved: i32,       // 0
}

//---------------------------------------------------------------------------------------------------------------------
//	目的:	フィルターの結果の書き込み先と、結果の番号
//---------------------------------------------------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HsrFilterTarget {
	pub data: HsrData,           // 書く表。raw は使わない
	pub other: HsrData,          // 元のチャンネルが書く表にないとき、その表。なければ raw が null
	pub source: HsrChannel,      // 元のチャンネル
	pub dest: HsrChannel,        // 書くチャンネル
	pub value_rows: HsrTimeAxis, // 結果が行ごとのとき、その時間軸
	pub value_first: i64,        // 最初の結果の番号
	pub first: i64,              // 渡す記録値の最初のステップ
	pub same: i32,               // 1:元のチャンネルに上書きする
	pub reserved: i32,           // 0
}

// 並びが HsRust.h と同じであることを、コンパイル時に確かめる
const _: () = {
	assert!(size_of::<HsrFilterTarget>() == 280 && offset_of!(HsrFilterTarget, value_first) == 256);
	assert!(size_of::<HsrAxis>() == 176 && offset_of!(HsrAxis, bins) == 168);
	assert!(size_of::<CrossState>() == 32 && offset_of!(CrossState, count) == 16);
	assert!(size_of::<BandState>() == 24 && offset_of!(BandState, inside) == 16);
};

/// hs_core の軸にする。知らない型や合わない大きさは None
/// # Safety
/// src.data.raw は raw_size byte 読めること。戻値を使う間、内容が変わらないこと
unsafe fn to_axis<'a>(src: &HsrAxis) -> Option<Axis<'a>> {
	Some(Axis {
		// SAFETY: 呼ぶ側の条件と同じ
		data: unsafe { to_view(&src.data) }?,
		rows: to_time_axis(&src.rows)?,
		channel: to_channel(&src.channel)?,
		from: src.from,
		to: src.to,
		tick: src.tick,
		bins: src.bins,
	})
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_hist2d_add
// [機能]	続いたステップを2次元頻度に数える
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(度数は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// x と y は null か有効な構造体で、それぞれの data.raw は raw_size byte 読めること。
/// count は count_len 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_hist2d_add(
	x: *const HsrAxis,
	y: *const HsrAxis,
	pos: i64,
	steps: i64,
	count: *mut u32,
	count_len: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (x, y) = unsafe { (to_axis(x.as_ref()?)?, to_axis(y.as_ref()?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let count = unsafe { to_slice_mut(count, count_len)? };
		hist::add(&x, &y, pos, steps, count).ok()
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_line_cross
// [機能]	閾値をまたぐ点を検索する
// [引数]	HsRust.h を参照
// [戻値]	次に調べる位置。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data は null か有効な構造体で、data.raw は raw_size byte 読めること。channel と state は null か有効な構造体、
/// old は old_len 個読めること。out は out_len 個の初期化済みの領域、found は null か1個の領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_line_cross(
	data: *const HsrData,
	channel: *const HsrChannel,
	top: i64,
	end: i64,
	correct: i32,
	cond: i32,
	threshold: f64,
	keep: u32,
	state: *mut CrossState,
	old: *const i64,
	old_len: i64,
	out: *mut i64,
	out_len: i64,
	found: *mut i64,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (view, channel) = unsafe { (to_view(data.as_ref()?)?, to_channel(channel.as_ref()?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (state, found) = unsafe { (state.as_mut()?, found.as_mut()?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (old, out) = unsafe { (to_slice(old, old_len)?, to_slice_mut(out, out_len)?) };
		let mut lines = Lines::new(old, out);
		let (range, cond) = ((top, end), Condition::from_code(cond));
		let next = autoline::cross(
			&view,
			&channel,
			range,
			correct != 0,
			cond,
			threshold,
			keep,
			state,
			&mut lines,
		)
		.ok()?;
		*found = i64::try_from(lines.len()).ok()?;
		Some(next)
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_line_band
// [機能]	指定値の範囲に入る点と出る点を検索する
// [引数]	HsRust.h を参照
// [戻値]	次に調べる位置。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data は null か有効な構造体で、data.raw は raw_size byte 読めること。channel と state は null か有効な構造体、
/// old は old_len 個読めること。out は out_len 個の初期化済みの領域、found は null か1個の領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_line_band(
	data: *const HsrData,
	channel: *const HsrChannel,
	top: i64,
	end: i64,
	correct: i32,
	cond: i32,
	low: f64,
	high: f64,
	state: *mut BandState,
	old: *const i64,
	old_len: i64,
	out: *mut i64,
	out_len: i64,
	found: *mut i64,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (view, channel) = unsafe { (to_view(data.as_ref()?)?, to_channel(channel.as_ref()?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (state, found) = unsafe { (state.as_mut()?, found.as_mut()?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let (old, out) = unsafe { (to_slice(old, old_len)?, to_slice_mut(out, out_len)?) };
		let mut lines = Lines::new(old, out);
		let (range, cond) = ((top, end), Condition::from_code(cond));
		let next = autoline::band(&view, &channel, range, correct != 0, cond, low, high, state, &mut lines).ok()?;
		*found = i64::try_from(lines.len()).ok()?;
		Some(next)
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_read
// [機能]	続いた位置の工学値を float で読む(遅れの補正なし)
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	window が 0 以外なら、無効な値とデータの外を f32::MAX にする
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data は null か有効な構造体で、data.raw は raw_size byte 読めること。channel は null か有効な構造体、
/// out は len 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_read(
	data: *const HsrData,
	channel: *const HsrChannel,
	pos: i64,
	window: i32,
	out: *mut f32,
	len: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (view, channel) = unsafe { (to_view(data.as_ref()?)?, to_channel(channel.as_ref()?)?) };
		// SAFETY: 呼ぶ側の条件と同じ
		let out = unsafe { to_slice_mut(out, len)? };
		if window != 0 {
			filter::read_window(&view, &channel, pos, out).ok()
		} else {
			filter::read(&view, &channel, pos, out).ok()
		}
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_smooth
// [機能]	移動平均か中央値を求める
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// src は len + window - 1 個読めること。lowest は null か1個、out は len 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_smooth(
	src: *const f32,
	window: i64,
	median: i32,
	lowest: *mut f32,
	out: *mut f32,
	len: i64,
) -> i32 {
	guard(|| {
		let src_len = len.checked_add(window)?.checked_sub(1)?;
		// SAFETY: 呼ぶ側の条件と同じ
		let (src, out) = unsafe { (to_slice(src, src_len)?, to_slice_mut(out, len)?) };
		let window = usize::try_from(window).ok()?;
		if median != 0 {
			// SAFETY: 呼ぶ側の条件と同じ
			filter::moving_median(src, window, unsafe { lowest.as_mut()? }, out).ok()
		} else {
			filter::moving_average(src, window, out).ok()
		}
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_lowest
// [機能]	中央値を分けて計算するときの、まとまりごとの lowest の初期値を求める
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// src は src_len 個読めること。lowest は blocks 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_lowest(
	src: *const f32,
	src_len: i64,
	window: i64,
	block: i64,
	lowest: *mut f32,
	blocks: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (src, out) = unsafe { (to_slice(src, src_len)?, to_slice_mut(lowest, blocks)?) };
		filter::block_lowest(src, usize::try_from(window).ok()?, usize::try_from(block).ok()?, out).ok()
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_fill_gaps
// [機能]	無効な区間を補間した FFT 用のデータを作る
// [引数]	HsRust.h を参照
// [戻値]	次の点の番号。引数が不正なら -1
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// src は len + 1 個読めること。out は len 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_fill_gaps(
	src: *const f32,
	min: f32,
	max: f32,
	top: i64,
	out: *mut f32,
	len: i64,
) -> i64 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (src, out) = unsafe { (to_slice(src, len.checked_add(1)?)?, to_slice_mut(out, len)?) };
		let next = filter::fill_gaps(src, &Limit::new(min, max), usize::try_from(top).ok()?, out).ok()?;
		i64::try_from(next).ok()
	})
	.unwrap_or(-1)
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_cut
// [機能]	実数FFTの結果の、通さない周波数の区画を 0 にする
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// spectrum は len 個の初期化済みの領域で、ほかから参照されていないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_cut(
	spectrum: *mut f32,
	len: i64,
	rate: f32,
	kind: i32,
	freq1: f64,
	freq2: f64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let spectrum = unsafe { to_slice_mut(spectrum, len)? };
		let pass = match kind {
			0 => Pass::Low(freq1),
			1 => Pass::High(freq1),
			2 => Pass::Band(freq1, freq2),
			_ => return None,
		};
		if spectrum.len() < 2 || !spectrum.len().is_multiple_of(2) {
			return None;
		}
		filter::cut(spectrum, rate, pass);
		Some(())
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_calculus
// [機能]	微分か積分を求める
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// src は、sum が null なら len + 1 個、そうでなければ len 個読めること。
/// sum は null か1個、out は len 個の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_calculus(
	src: *const f32,
	min: f32,
	max: f32,
	factor: f64,
	sum: *mut f64,
	out: *mut f32,
	len: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (sum, out) = unsafe { (sum.as_mut(), to_slice_mut(out, len)?) };
		let limit = Limit::new(min, max);
		// SAFETY: 呼ぶ側の条件と同じ
		let src = unsafe { to_slice(src, len.checked_add(sum.is_none().into())?)? };
		match sum {
			Some(sum) => filter::integrate(src, &limit, factor, sum, out),
			None => filter::differentiate(src, &limit, factor, out),
		}
		Some(())
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_filter_write
// [機能]	結果をチャンネルに書く
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(記録値は変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// target は null か有効な構造体で、target.other.raw は null か raw_size byte 読めること。
/// raw は target の first 行目からの raw_rows 行の初期化済みの領域で、ほかから参照されていないこと。
/// value は value_len 個読めること。target.data.raw は使わない
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_filter_write(
	target: *const HsrFilterTarget,
	raw: *mut u8,
	raw_rows: i64,
	from: i64,
	to: i64,
	value: *const f32,
	value_len: i64,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let t = unsafe { target.as_ref()? };
		let (data, dest) = (&t.data, &t.dest);
		// SAFETY: 呼ぶ側の条件と同じ
		let (raw, value) = unsafe {
			(
				to_slice_mut(raw, raw_rows.checked_mul(data.step_size)?)?,
				to_slice(value, value_len)?,
			)
		};
		let target = Target {
			step_size: usize::try_from(data.step_size).ok()?,
			abs_steps: data.abs_steps,
			steps: data.steps,
			first: t.first,
			other: if t.other.raw.is_null() {
				None
			} else {
				// SAFETY: 呼ぶ側の条件と同じ
				Some(unsafe { to_view(&t.other) }?)
			},
			source: to_channel(&t.source)?,
			dest: to_channel(dest)?,
			same: t.same != 0,
		};
		let values = Values {
			values: value,
			first: t.value_first,
			rows: to_time_axis(&t.value_rows)?,
		};
		let limit = Limit::new(dest.min_limit, dest.max_limit);
		filter::write_back(raw, &target, &limit, (from, to), &values).ok()
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_fft_real
// [機能]	単精度の実数FFTを行う
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正(データは変えない)
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data は len 個の初期化済みの領域で、ほかと重ならないこと。table は len / 4 の2倍の個数を読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_fft_real(data: *mut f32, len: i64, inverse: i32, table: *const f32) -> i32 {
	guard(|| {
		let quarter = len / 4;
		// SAFETY: 呼ぶ側の条件と同じ
		let (data, table) = unsafe { (to_slice_mut(data, len)?, to_slice(table, quarter * 2)?) };
		let (w, c) = table.split_at(usize::try_from(quarter).ok()?);
		fft::transform(data, inverse != 0, w, c).ok()
	})
	.is_some()
	.into()
}

//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
// [関数]	hsr_resample
// [機能]	周波数を変換した記録値を作る
// [引数]	HsRust.h を参照
// [戻値]	1:成功、0:引数が不正
// [備考]	なし
//+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
/// # Safety
/// data は null か有効な構造体で、data.raw は raw_size byte 読めること。channel は channels 個読めること。
/// out は steps × data.step_size byte の初期化済みの領域で、ほかと重ならないこと
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hsr_resample(
	data: *const HsrData,
	channel: *const HsrChannel,
	channels: i64,
	ratio: f32,
	top: i64,
	steps: i64,
	out: *mut u8,
) -> i32 {
	guard(|| {
		// SAFETY: 呼ぶ側の条件と同じ
		let (view, channel) = unsafe { (to_view(data.as_ref()?)?, to_slice(channel, channels)?) };
		let size = i64::try_from(view.step_size()).ok()?;
		// SAFETY: 呼ぶ側の条件と同じ
		let out = unsafe { to_slice_mut(out, steps.checked_mul(size)?)? };
		let channel = channel.iter().map(to_channel).collect::<Option<Vec<_>>>()?;
		resample::resample(&view, &channel, ratio, top, out).ok()
	})
	.is_some()
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::ptr::{null, null_mut};

	// null と長さの不正は、何もせずに失敗を返す
	#[test]
	fn arguments() {
		let mut data = [1.0f32; 8];
		// SAFETY: null か、この試験の中の有効な領域だけを、正しい長さで渡す
		unsafe {
			assert_eq!(hsr_hist2d_add(null(), null(), 0, 1, null_mut(), 0), 0);
			assert_eq!(hsr_filter_read(null(), null(), 0, 0, null_mut(), 0), 0);
			assert_eq!(hsr_filter_smooth(null(), 3, 1, null_mut(), null_mut(), 1), 0);
			assert_eq!(hsr_filter_smooth(data.as_ptr(), 0, 0, null_mut(), null_mut(), 0), 0);
			assert_eq!(hsr_filter_smooth(null(), i64::MAX, 0, null_mut(), null_mut(), 9), 0);
			assert_eq!(hsr_filter_fill_gaps(null(), 0.0, 0.0, 0, null_mut(), -1), -1);
			assert_eq!(hsr_filter_cut(data.as_mut_ptr(), 8, 1.0, 9, 0.0, 0.0), 0);
			assert_eq!(hsr_filter_cut(data.as_mut_ptr(), 7, 1.0, 0, 0.0, 0.0), 0);
			assert_eq!(
				hsr_filter_calculus(null(), 0.0, 0.0, 1.0, null_mut(), null_mut(), i64::MAX),
				0
			);
			assert_eq!(hsr_filter_lowest(null(), 9, 3, 4, null_mut(), 2), 0);
			assert_eq!(hsr_filter_lowest(data.as_ptr(), 8, 3, 0, null_mut(), 0), 0);
			assert_eq!(hsr_filter_write(null(), null_mut(), 0, 0, 0, null(), 0), 0);
			assert_eq!(hsr_fft_real(data.as_mut_ptr(), 8, 0, null()), 0);
			assert_eq!(hsr_fft_real(data.as_mut_ptr(), -8, 0, null()), 0);
			assert_eq!(hsr_resample(null(), null(), 0, 1.0, 0, 0, null_mut()), 0);
		}
		assert_eq!(data, [1.0; 8]);
	}
}
